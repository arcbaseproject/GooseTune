#define _GNU_SOURCE
#include <fcntl.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdio.h>
#include <string.h>
#include <unistd.h>
typedef struct { uint8_t *data; int64_t len; } bytes;
bool gt_root(void) { return getuid() == 0 || geteuid() == 0; }
/* Procfs and sysfs attributes may report zero size. Read the first line directly. */
int64_t gt_read(bytes path, bytes out) {
    char name[512];
    if (path.len < 1 || (size_t)path.len >= sizeof name || out.len < 2) return 0;
    memcpy(name, path.data, path.len);
    name[path.len] = 0;
    FILE *f = fopen(name, "r");
    if (!f) return 0;
    char *line = fgets((char *)out.data, (int)out.len, f);
    fclose(f);
    return line ? (int64_t)strcspn(line, "\r\n") : 0;
}

#include <spawn.h>
#include <sys/wait.h>
#include <errno.h>
extern char **environ;
static pid_t child;
static int errors = -1;
static char detail[512];
int64_t gt_error(bytes out) {
    size_t n = strnlen(detail, sizeof detail);
    if (out.len <= 0) return 0;
    if (n > (size_t)out.len) n = (size_t)out.len;
    memcpy(out.data, detail, n);
    return (int64_t)n;
}
static int32_t authorize(char *args[]) {
    if (child) return -1;
    pid_t pid;
    int fds[2];
    detail[0] = 0;
    if (pipe2(fds, O_CLOEXEC | O_NONBLOCK)) return -1;
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, fds[1], STDERR_FILENO);
    int error = posix_spawn(&pid, "/usr/bin/pkexec", &actions, NULL, args, environ);
    posix_spawn_file_actions_destroy(&actions);
    close(fds[1]);
    if (error) {
        snprintf(detail, sizeof detail, "Cannot start pkexec: %s", strerror(error));
        close(fds[0]);
        return -1;
    }
    errors = fds[0];
    child = pid;
    return 1;
}
int32_t gt_apply(int32_t which) {
    static char *const modes[] = {"powersave", "performance", "restore"};
    if (which < 0 || which > 2) return -1;
    char *args[] = {"pkexec", "/usr/libexec/goosetune-helper", modes[which], NULL};
    return authorize(args);
}
int32_t gt_sysctl(int32_t key, bytes text, bool persist) {
    if (key == 2) {
        char *args[] = {"pkexec", "/usr/libexec/goosetune-helper", "restore-sysctl", NULL};
        return authorize(args);
    }
    if (key < 0 || key > 1 || text.len < 1 || text.len > 3) return -1;
    char number[4] = {0};
    for (int64_t i = 0; i < text.len; ++i) {
        if (text.data[i] < '0' || text.data[i] > '9') return -1;
        number[i] = (char)text.data[i];
    }
    char *args[] = {"pkexec", "/usr/libexec/goosetune-helper", "sysctl",
        key ? "vm.vfs_cache_pressure" : "vm.swappiness", number,
        persist ? "persistent" : "temporary", NULL};
    return authorize(args);
}
int32_t gt_progress(void) {
    int status;
    if (!child) return 0;
    pid_t p = waitpid(child, &status, WNOHANG);
    if (!p || (p < 0 && errno == EINTR)) return 1;
    child = 0;
    ssize_t n = read(errors, detail, sizeof detail-1);
    close(errors); errors = -1;
    detail[n > 0 ? n : 0] = 0;
    detail[strcspn(detail, "\r\n")] = 0;
    if (p < 0 || !WIFEXITED(status)) return -1;
    if (WEXITSTATUS(status) == 126 || WEXITSTATUS(status) == 127) return -2;
    return WEXITSTATUS(status) == 0 ? 2 : -1;
}

#include <stdlib.h>
int64_t gt_identity(int32_t kind, bytes out) {
    if (out.len < 2) return 0;
    if (kind == 1) {
        const char *v = getenv("XDG_CURRENT_DESKTOP");
        if (!v || !*v) v = getenv("XDG_SESSION_DESKTOP");
        if (!v || !*v) return 0;
        return snprintf((char *)out.data, out.len, "%.*s", (int)out.len - 1, v);
    }
    FILE *f = fopen("/etc/os-release", "r");
    if (!f) f = fopen("/usr/lib/os-release", "r");
    if (!f) return 0;
    char line[512]; int64_t n = 0;
    while (fgets(line, sizeof line, f)) {
        if (strncmp(line, "PRETTY_NAME=", 12)) continue;
        char *start = line + 12;
        if (*start == '"' || *start == '\'') ++start;
        start[strcspn(start, "\r\n\"'")] = 0;
        n = snprintf((char *)out.data, out.len, "%.*s", (int)out.len - 1, start);
        break;
    }
    fclose(f);
    return n;
}

#include <strings.h>
bool gt_matches(bytes text, bytes query) {
    if (!query.len) return true;
    for (int64_t i = 0; i + query.len <= text.len; ++i)
        if (strncasecmp((const char *)text.data + i, (const char *)query.data, query.len) == 0) return true;
    return false;
}

#include <sys/resource.h>
int32_t gt_nice(int64_t pid) {
    if (pid <= 0 || pid > INT32_MAX) return -100;
    errno = 0;
    int priority = getpriority(PRIO_PROCESS, (id_t)pid);
    return errno ? -100 : priority;
}

bool gt_valid_sysctl(int32_t key, bytes value) {
    if (key == 2) return true;
    if (key < 0 || key > 1 || value.len < 1 || value.len > 3 ||
        (value.len > 1 && value.data[0] == '0')) return false;
    int n = 0;
    for (int64_t i = 0; i < value.len; ++i) {
        if (value.data[i] < '0' || value.data[i] > '9') return false;
        n = n * 10 + value.data[i] - '0';
    }
    return n <= (key ? 100 : 200);
}
bool gt_nixos(void) { return !access("/etc/NIXOS", F_OK) || !access("/run/current-system/nixos-version", F_OK); }
