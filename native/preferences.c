#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <stdbool.h>
#include <fcntl.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>
#include <unistd.h>

static int config_dir(int create) {
    char base[4096];
    const char *xdg = getenv("XDG_CONFIG_HOME"), *home = getenv("HOME");
    int n;
    if (xdg && *xdg == '/') n = snprintf(base, sizeof base, "%s", xdg);
    else if (home && *home == '/') n = snprintf(base, sizeof base, "%s/.config", home);
    else return -1;
    if (n >= (int)sizeof base) return -1;
    if (create && mkdir(base, 0700) && errno != EEXIST) return -1;
    int parent = open(base, O_DIRECTORY | O_CLOEXEC);
    if (parent < 0) return -1;
    if (create && mkdirat(parent, "goosetune", 0700) && errno != EEXIST) { close(parent); return -1; }
    int fd = openat(parent, "goosetune", O_DIRECTORY | O_CLOEXEC | O_NOFOLLOW);
    close(parent);
    return fd;
}
int32_t gt_load(void) {
    int dir = config_dir(0);
    if (dir < 0) return errno == ENOENT ? 0 : -1;
    int fd = openat(dir, "preferences", O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
    int error = errno;
    close(dir);
    if (fd < 0) return error == ENOENT ? 0 : -1;
    char buf[16] = {0};
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    unsigned bits;
    int used = 0;
    if (n > 0 && sscanf(buf, "v2 %u%n", &bits, &used) == 1 && bits < 256 && used + 1 == n && buf[used] == '\n') return (int32_t)bits;
    return n == 2 && buf[0] >= '0' && buf[0] <= '7' && buf[1] == '\n' ? buf[0] - '0' : -1;
}
int32_t gt_save(int32_t bits) {
    if (bits < 0 || bits > 255) return 0;
    int dir = config_dir(1);
    if (dir < 0) return 0;
    char tmp[64], data[16];
    int length = snprintf(data, sizeof data, "v2 %d\n", bits);
    snprintf(tmp, sizeof tmp, ".preferences.%ld", (long)getpid());
    int fd = openat(dir, tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    int ok = 0;
    if (fd >= 0) {
        ok = write(fd, data, length) == length && fsync(fd) == 0;
        if (close(fd)) ok = 0;
        if (ok) ok = renameat(dir, tmp, dir, "preferences") == 0 && fsync(dir) == 0;
        if (!ok) unlinkat(dir, tmp, 0);
    }
    close(dir);
    return ok;
}


bool gt_system_light(void) {
    const char *theme = getenv("GTK_THEME");
    if (theme && *theme) return !strstr(theme, "dark") && !strstr(theme, "Dark");
    const char *scheme = getenv("COLORFGBG");
    if (scheme) {
        const char *bg = strrchr(scheme, ';');
        if (bg) return atoi(bg + 1) >= 7 && atoi(bg + 1) != 8;
    }
    return false;
}

#include <time.h>
int gt_state_dir(void) {
    const char *xdg = getenv("XDG_STATE_HOME"), *home = getenv("HOME");
    char base[4096];
    if (xdg && *xdg == '/') {
        if (snprintf(base, sizeof base, "%s", xdg) >= (int)sizeof base) return -1;
    } else {
        if (!home || *home != '/' || snprintf(base, sizeof base, "%s/.local/state", home) >= (int)sizeof base) return -1;
    }
    /* The standard default's parent may be missing in a fresh home directory. */
    if ((!xdg || *xdg != '/') && access(base, F_OK) != 0) {
        char *end = strrchr(base, '/');
        *end = 0;
        if (mkdir(base, 0700) && errno != EEXIST) return -1;
        *end = '/';
    }
    if (mkdir(base, 0700) && errno != EEXIST) return -1;
    int parent = open(base, O_DIRECTORY | O_CLOEXEC);
    if (parent < 0) return -1;
    if (mkdirat(parent, "goosetune", 0700) && errno != EEXIST) { close(parent); return -1; }
    int dir = openat(parent, "goosetune", O_NOFOLLOW | O_DIRECTORY | O_CLOEXEC);
    close(parent);
    return dir;
}
int32_t gt_log(int32_t event, int32_t status) {
    int dir = gt_state_dir();
    if (dir < 0) return 0;
    struct stat st;
    if (!fstatat(dir, "events.log", &st, AT_SYMLINK_NOFOLLOW) && S_ISREG(st.st_mode) && st.st_size > 65536)
        renameat(dir, "events.log", dir, "events.previous.log");
    int fd = openat(dir, "events.log", O_WRONLY | O_APPEND | O_CREAT | O_NOFOLLOW | O_NONBLOCK, 0600);
    close(dir);
    if (fd < 0) return 0;
    int ok = !fstat(fd, &st) && S_ISREG(st.st_mode) && dprintf(fd, "%lld event=%d status=%d\n", (long long)time(NULL), event, status) > 0;
    close(fd);
    return ok;
}
