#define _POSIX_C_SOURCE 200809L
#include <pthread.h>
#include <fcntl.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

typedef struct { unsigned char *data; int64_t len; } bytes;
static pthread_t worker;
static atomic_int cancel_run, done;
static int active, kind;
static char result[160], previous[4][160];
static volatile uint64_t checksum;
static double now(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ts.tv_sec + ts.tv_nsec * 1e-9;
}
extern int gt_state_dir(void);
static int compare_result(int id, const char *value) {
    int dir = gt_state_dir();
    if (dir < 0) return 0;
    char name[32], tmp[64];
    snprintf(name, sizeof name, "benchmark-%d", id);
    snprintf(tmp, sizeof tmp, ".benchmark-%d-%ld", id, (long)getpid());
    int old = openat(dir, name, O_RDONLY | O_NOFOLLOW | O_NONBLOCK);
    if (old >= 0) {
        ssize_t n = read(old, previous[id], sizeof previous[id]-1);
        if (n > 0) previous[id][n] = 0;
        close(old);
    }
    int fd = openat(dir, tmp, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0600);
    int ok = 0;
    if (fd >= 0) {
        size_t len = strlen(value);
        ok = write(fd, value, len) == (ssize_t)len && fsync(fd) == 0;
        if (close(fd)) ok = 0;
        if (ok) ok = renameat(dir, tmp, dir, name) == 0;
        if (!ok) unlinkat(dir, tmp, 0);
    }
    close(dir);
    return ok;
}
static void *measure(void *unused) {
    (void)unused;
    const size_t chunk = 1024 * 1024;
    unsigned char *a = calloc(1, chunk), *b = calloc(1, chunk);
    FILE *file = kind == 2 ? tmpfile() : NULL;
    int ok = a && b && (kind != 2 || file);
    double start = now(), worst = 0;
    uint64_t hash = 1;
    int steps = 0, limit = kind == 2 ? 16 : 128;
    while (ok && steps < limit && !atomic_load(&cancel_run) && now() - start < 3.0) {
        if (kind == 0) {
            for (int j = 0; j < 100000; ++j) hash = hash * 6364136223846793005ULL + 1;
        } else if (kind == 1) {
            a[steps] = (unsigned char)(steps + 1);
            memcpy(b, a, chunk);
            /* Make the copied span observable to the compiler. */
            __asm__ volatile("" : : "r"(b) : "memory");
        } else if (kind == 2) {
            ok = fwrite(a, 1, chunk, file) == chunk;
        } else {
            struct timespec delay = {0, 2000000};
            double t = now();
            nanosleep(&delay, NULL);
            double late = now() - t - .002;
            if (late > worst) worst = late;
        }
        ++steps;
    }
    if (file) { ok = ok && fflush(file) == 0 && fsync(fileno(file)) == 0; fclose(file); }
    double seconds = now() - start;
    checksum = hash;
    free(a); free(b);
    if (atomic_load(&cancel_run)) snprintf(result, sizeof result, "Cancelled");
    else if (!ok || seconds <= 0) snprintf(result, sizeof result, "Measurement failed");
    else if (kind == 0) snprintf(result, sizeof result, "%.1f million integer iterations/s", steps * .1 / seconds);
    else if (kind == 3) snprintf(result, sizeof result, "%.2f ms maximum wake-up delay", worst * 1000);
    else snprintf(result, sizeof result, "%.1f MiB/s", steps / seconds);
    atomic_store(&done, 1);
    return NULL;
}
int32_t gt_bench(int32_t k) {
    if (active || k < 0 || k > 3) return 0;
    kind = k; atomic_store(&done, 0); atomic_store(&cancel_run, 0);
    active = pthread_create(&worker, NULL, measure, NULL) == 0;
    return active;
}
void gt_cancel(void) { atomic_store(&cancel_run, 1); }
void gt_bench_stop(void) { gt_cancel(); if (active) pthread_join(worker, NULL); active = 0; }
int64_t gt_bench_result(bytes out) {
    if (!active || !atomic_load(&done)) return 0;
    pthread_join(worker, NULL); active = 0;
    int persist = atomic_load(&cancel_run) || !strcmp(result, "Measurement failed") || compare_result(kind, result);
    int n = snprintf((char *)out.data, out.len, "%s%s   |   Previous: %s", result, persist ? "" : " (could not save)",
                     previous[kind][0] ? previous[kind] : "No result");
    if (!atomic_load(&cancel_run) && strcmp(result, "Measurement failed"))
        snprintf(previous[kind], sizeof previous[kind], "%s", result);
    return n >= out.len ? out.len - 1 : n;
}
