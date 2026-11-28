#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <signal.h>
#include <spawn.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>

typedef struct { uint8_t *data; int64_t len; } bytes;
extern char **environ;
typedef struct { const char *tool, *verb; int count; } operation;
static const operation operations[] = {
    {"profile", "list", 0}, {"profile", "preview", 1}, {"profile", "create", 2},
    {"profile", "edit", 2}, {"profile", "duplicate", 2}, {"profile", "import", 1},
    {"profile", "export", 2}, {"profile", "apply", 1}, {"device", "history", 0},
    {"device", "backup", 1}, {"diagnostics", "startup", 0}, {"diagnostics", "trim", 0},
    {"diagnostics", "connections", 0}, {"diagnostics", "filesystems", 0},
    {"diagnostics", "health", 1}, {"diagnostics", "graphics", 0},
    {"diagnostics", "latency", 1}, {"diagnostics", "gamemode", 0}, {"diagnostics", "providers", 0},
    {"device", "inspect", 2}, {"device", "apply", 3}, {"device", "restore", 0}
};
static pid_t job;
static int output = -1, truncated;
static char report[8192];
static size_t used;
static void drain(void) {
    char chunk[1024];
    for (int i = 0; i < 32; ++i) {
        ssize_t n = read(output, chunk, sizeof chunk);
        if (n <= 0) break;
        size_t room = sizeof report - used - 1;
        size_t put = (size_t)n < room ? (size_t)n : room;
        memcpy(report + used, chunk, put);
        used += put;
        if (put != (size_t)n) truncated = 1;
    }
}
int32_t gt_command(int32_t which, bytes a, bytes b, bytes c) {
    if (!job) { used = 0; report[0] = 0; truncated = 0; }
    if (job || which < 0 || (size_t)which >= sizeof operations / sizeof *operations) return -1;
    const operation *op = &operations[which];
    char exe[PATH_MAX], arg[3][1024];
    ssize_t len = readlink("/proc/self/exe", exe, sizeof exe - 1);
    if (len < 1) return -1;
    exe[len] = 0;
    char *tail = strrchr(exe, '/') + 1;
    size_t space = sizeof exe - (tail - exe);
    if (snprintf(tail, space, "goosetune-%s", op->tool) >= (int)space) return -1;
    char *argv[] = {exe, (char *)op->verb, "--", NULL, NULL, NULL, NULL};
    bytes values[] = {a, b, c};
    for (int i = 0; i < op->count; ++i) {
        if (values[i].len <= 0 || (size_t)values[i].len >= sizeof arg[i] ||
            memchr(values[i].data, 0, values[i].len)) return -1;
        memcpy(arg[i], values[i].data, values[i].len);
        arg[i][values[i].len] = 0;
        argv[3+i] = arg[i];
    }
    if (!op->count) argv[2] = NULL;
    int in[2], out[2];
    if (pipe2(out, O_CLOEXEC)) return -1;
    if (pipe2(in, O_CLOEXEC)) { close(out[0]); close(out[1]); return -1; }
    /* Only the GUI's confirmed Apply and Restore actions supply an affirmative answer. */
    if (which == 7 || which == 20 || which == 21) {
        if (write(in[1], "y\n", 2) != 2) { close(in[0]); close(in[1]); close(out[0]); close(out[1]); return -1; }
    }
    close(in[1]);
    posix_spawn_file_actions_t actions;
    posix_spawn_file_actions_init(&actions);
    posix_spawn_file_actions_adddup2(&actions, in[0], STDIN_FILENO);
    posix_spawn_file_actions_adddup2(&actions, out[1], STDOUT_FILENO);
    posix_spawn_file_actions_adddup2(&actions, out[1], STDERR_FILENO);
    pid_t pid;
    int error = posix_spawn(&pid, exe, &actions, NULL, argv, environ);
    posix_spawn_file_actions_destroy(&actions);
    close(in[0]); close(out[1]);
    if (error) { close(out[0]); return -1; }
    job = pid; output = out[0];
    fcntl(output, F_SETFL, O_NONBLOCK);
    used = 0; truncated = 0;
    return 1;
}
int32_t gt_command_poll(void) {
    if (!job) return 0;
    drain();
    int status;
    pid_t rc = waitpid(job, &status, WNOHANG);
    if (!rc || (rc < 0 && errno == EINTR)) return 1;
    drain(); close(output); job = 0; output = -1;
    report[used] = 0;
    return rc > 0 && WIFEXITED(status) && WEXITSTATUS(status) == 0 ? 2 : -2;
}
int64_t gt_report(int32_t row, bytes out) {
    if (row < 0 || out.len < 2) return 0;
    const char *line = report;
    while (row--) {
        line = strchr(line, '\n');
        if (!line) return 0;
        ++line;
    }
    if (!*line && truncated) line = "Further output omitted";
    if (!*line) return 0;
    size_t n = strcspn(line, "\n");
    n = n < (size_t)out.len ? n : (size_t)out.len-1;
    if (!n) { out.data[0] = ' '; return 1; }
    memcpy(out.data, line, n);
    return n;
}
