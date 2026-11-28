#define _POSIX_C_SOURCE 200809L
#include <spawn.h>
#include <sys/wait.h>
extern char **environ;
#include <glob.h>
#include <pthread.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <dirent.h>
#include <fcntl.h>
#include <errno.h>
#include <unistd.h>

typedef struct { uint8_t *data; int64_t len; } bytes;
enum { MAX_ROWS = 4096, ROW_SIZE = 384 };
typedef struct { char rows[MAX_ROWS][ROW_SIZE]; int count; bool truncated; } snapshot;
static snapshot buffers[2];
static snapshot *current = &buffers[0], *next = &buffers[1];
static pthread_t thread;
static pthread_mutex_t mutex = PTHREAD_MUTEX_INITIALIZER;
static bool running, finished;
static int category;
static const char *const sources[][16] = {
    {"/sys/class/drm/card[0-9]*/device/vendor", "/sys/class/drm/card[0-9]*/device/device",
     "/sys/class/drm/card[0-9]*/device/gpu_busy_percent", "/sys/class/drm/card[0-9]*/device/mem_info_vram_used",
     "/sys/class/drm/card[0-9]*/device/power_dpm_force_performance_level",
     "/sys/class/drm/card[0-9]*/device/hwmon/hwmon*/temp1_input", "/sys/class/drm/card[0-9]*/device/hwmon/hwmon*/power1_average"},
    {"/proc/sys/vm/swappiness", "/proc/sys/vm/dirty_*", "/proc/sys/vm/overcommit_memory",
     "/proc/sys/kernel/sched_*", "/proc/sys/net/ipv4/tcp_*mem", "/proc/sys/net/ipv4/tcp_*congestion_control",
     "/proc/sys/fs/file-max", "/proc/sys/fs/inotify/max_*", "/proc/sys/kernel/osrelease"},
    {"/sys/block/*/device/model", "/sys/block/*/queue/scheduler", "/sys/block/*/queue/discard_max_bytes",
     "/sys/block/*/size", "/sys/block/*/*/partition", "/sys/block/zram*/mm_stat"},
    {"/sys/class/net/*/operstate", "/sys/class/net/*/mtu", "/sys/class/net/*/statistics/rx_bytes",
     "/sys/class/net/*/statistics/tx_bytes", "/sys/class/net/*/statistics/rx_errors", "/sys/class/net/*/statistics/tx_errors"},
    {"/sys/devices/system/cpu/cpufreq/policy*/scaling_cur_freq", "/sys/devices/system/cpu/cpufreq/policy*/energy_performance_preference",
     "/sys/devices/system/cpu/cpufreq/boost", "/sys/devices/system/cpu/intel_pstate/no_turbo",
     "/sys/devices/system/cpu/cpu0/topology/physical_package_id", "/sys/devices/system/cpu/cpu0/topology/thread_siblings_list", "/sys/devices/system/cpu/cpu0/cpuidle/state*/name", "/sys/devices/system/cpu/cpu0/cpuidle/state*/time",
     "/sys/class/hwmon/hwmon*/name", "/sys/class/hwmon/hwmon*/temp*_input"}
};
/* Only fixed, unprivileged status queries. timeout also bounds shutdown. */
static void service_status(void) {
    char *systemd[] = {"timeout", "4", "/usr/bin/systemctl", "--no-pager", "--plain",
                       "--no-legend", "list-units", "--type=service", "--all", NULL};
    char *openrc[] = {"timeout", "4", "/sbin/rc-status", "--all", "--nocolor", NULL};
    char **args = access("/run/systemd/system", F_OK) == 0 ? systemd : openrc;
    if (access(args[2], X_OK) || access("/usr/bin/timeout", X_OK)) {
        snprintf(next->rows[next->count++], ROW_SIZE, "Service status provider unavailable");
        return;
    }
    int fds[2];
    if (pipe(fds)) goto failed;
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_addclose(&actions, fds[0]);
    posix_spawn_file_actions_adddup2(&actions, fds[1], STDOUT_FILENO);
    posix_spawn_file_actions_addclose(&actions, fds[1]);
    pid_t pid;
    int error = posix_spawn(&pid, "/usr/bin/timeout", &actions, NULL, args, environ);
    posix_spawn_file_actions_destroy(&actions);
    close(fds[1]);
    if (error) { close(fds[0]); goto failed; }
    FILE *f = fdopen(fds[0], "r");
    if (f) {
        char line[ROW_SIZE];
        while (fgets(line, sizeof line, f)) {
            line[strcspn(line, "\r\n")] = 0;
            if (!*line) continue;
            if (next->count < MAX_ROWS) strcpy(next->rows[next->count++], line);
            else next->truncated = true;
        }
        fclose(f);
    } else close(fds[0]);
    int status;
    if (waitpid(pid, &status, 0) == pid && WIFEXITED(status) && !WEXITSTATUS(status)) return;
failed:
    strcpy(next->rows[0], "Service manager status query failed");
    next->count = 1;
}
static void sysctls(const char *directory, int depth) {
    if (depth > 12) return;
    DIR *entries = opendir(directory);
    if (!entries) return;
    struct dirent *entry;
    while ((entry = readdir(entries))) {
        if (entry->d_name[0] == '.') continue;
        if (next->count == MAX_ROWS) { next->truncated = true; break; }
        char path[512];
        int n = snprintf(path, sizeof path, "%s/%s", directory, entry->d_name);
        if (n < 0 || n >= (int)sizeof path) continue;
        struct stat st;
        if (lstat(path, &st)) continue;
        if (S_ISDIR(st.st_mode)) { sysctls(path, depth + 1); continue; }
        if (!S_ISREG(st.st_mode)) continue;
        char key[240];
        const char *rel = path + strlen("/proc/sys/");
        if (strlen(rel) >= sizeof key) continue;
        strcpy(key, rel);
        for (char *c = key; *c; ++c) if (*c == '/') *c = '.';
        /* Reading stat_refresh initiates work inside the kernel. */
        char value[110] = "Unavailable";
        if (!strcmp(key, "vm.stat_refresh") || !(st.st_mode & 0444)) {
            strcpy(value, "Action interface");
        } else {
            int fd = open(path, O_RDONLY | O_NOFOLLOW | O_NONBLOCK | O_CLOEXEC);
            if (fd >= 0) {
                ssize_t bytes = read(fd, value, sizeof value-1);
                close(fd);
                if (bytes <= 0) strcpy(value, "Unavailable");
                else { value[bytes] = 0; value[strcspn(value, "\r\n")] = 0; }
            }
        }
        snprintf(next->rows[next->count++], ROW_SIZE, "%s    %s", key, value);
    }
    closedir(entries);
}
static int compare_rows(const void *a, const void *b) { return strcmp(a, b); }
static void *collect(void *unused) {
    (void)unused;
    next->count = 0;
    next->truncated = false;
    if (category == 1) {
        sysctls("/proc/sys", 0);
        qsort(next->rows, next->count, sizeof *next->rows, compare_rows);
    } else if (category == 5) service_status();
    else for (size_t j = 0; sources[category][j]; ++j) {
        glob_t paths = {0};
        if (glob(sources[category][j], 0, NULL, &paths) == 0) {
            for (size_t k = 0; k < paths.gl_pathc; ++k) {
                if (next->count == MAX_ROWS) { next->truncated = true; break; }
                const char *path = paths.gl_pathv[k];
                FILE *f = fopen(path, "r");
                char value[128] = "";
                if (f) {
                    if (!fgets(value, sizeof value, f)) value[0] = 0;
                    fclose(f);
                    value[strcspn(value, "\r\n")] = 0;
                }
                snprintf(next->rows[next->count++], ROW_SIZE, "%s    %s", path, *value ? value : "Unavailable");
            }
        }
        globfree(&paths);
    }
    pthread_mutex_lock(&mutex);
    finished = true;
    pthread_mutex_unlock(&mutex);
    return NULL;
}
bool gt_scan(int kind) {
    if (running || kind < 0 || kind > 5) return false;
    category = kind;
    current->count = 0;
    finished = false;
    running = pthread_create(&thread, NULL, collect, NULL) == 0;
    return running;
}
int32_t gt_count(void) {
    if (running) {
        pthread_mutex_lock(&mutex);
        bool done = finished;
        pthread_mutex_unlock(&mutex);
        if (!done) return -1;
        pthread_join(thread, NULL);
        snapshot *old = current; current = next; next = old;
        running = false;
    }
    return current->count;
}
int64_t gt_row(int32_t i, bytes query, bytes out) {
    if (i < 0 || i >= current->count || query.len >= 256 || out.len < ROW_SIZE) return 0;
    char filter[256];
    memcpy(filter, query.data, query.len);
    filter[query.len] = 0;
    if (!strstr(current->rows[i], filter)) return 0;
    size_t n = strlen(current->rows[i]);
    memcpy(out.data, current->rows[i], n);
    return n;
}
bool gt_truncated(void) { return current->truncated; }
void gt_stop(void) { if (running) { pthread_join(thread, NULL); running = false; } }
