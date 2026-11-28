#define _POSIX_C_SOURCE 200809L
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#include <stdlib.h>
#include <math.h>

typedef struct { unsigned char *data; int64_t len; } bytes;
static struct {
    unsigned long long swap_total, swap_free, buffers, huge_total, huge_free;
    int known;
    double pressure[3];
} snapshot;
static void memory(FILE *f) {
    char line[256], name[80];
    unsigned long long value;
    while (f && fgets(line, sizeof line, f)) {
        if (sscanf(line, "%79s %llu", name, &value) != 2) continue;
        if (!strcmp(name, "SwapTotal:")) { snapshot.swap_total = value; snapshot.known |= 1; }
        if (!strcmp(name, "SwapFree:")) { snapshot.swap_free = value; snapshot.known |= 2; }
        if (!strcmp(name, "Buffers:")) { snapshot.buffers = value; snapshot.known |= 4; }
        if (!strcmp(name, "HugePages_Total:")) { snapshot.huge_total = value; snapshot.known |= 8; }
        if (!strcmp(name, "HugePages_Free:")) { snapshot.huge_free = value; snapshot.known |= 16; }
    }
}
static double pressure(FILE *f) {
    char line[256];
    double value;
    while (f && fgets(line, sizeof line, f)) {
        if (sscanf(line, "some avg10=%lf", &value) == 1 && isfinite(value) && value >= 0 && value <= 100) return value;
    }
    return -1;
}
void gt_metrics(void) {
    snapshot.known = 0;
    FILE *f = fopen("/proc/meminfo", "r");
    memory(f);
    if (f) fclose(f);
    const char *paths[] = {"/proc/pressure/cpu", "/proc/pressure/memory", "/proc/pressure/io"};
    for (int i = 0; i < 3; ++i) {
        f = fopen(paths[i], "r");
        snapshot.pressure[i] = pressure(f);
        if (f) fclose(f);
    }
}
double gt_metric(int32_t kind) {
    switch (kind) {
    case 0: return (snapshot.known & 3) == 3 && snapshot.swap_total >= snapshot.swap_free ?
        (snapshot.swap_total - snapshot.swap_free) * 1024. : -1;
    case 1: return snapshot.known & 1 ? snapshot.swap_total * 1024. : -1;
    case 2: return snapshot.known & 4 ? snapshot.buffers * 1024. : -1;
    case 3: return snapshot.known & 8 ? (double)snapshot.huge_total : -1;
    case 4: return snapshot.known & 16 ? (double)snapshot.huge_free : -1;
    default: return kind >= 5 && kind <= 7 ? snapshot.pressure[kind - 5] : -1;
    }
}

#include <glob.h>
static char sensors[6][512];
static void sensor_path(int i, const char *pattern) {
    glob_t found = {0};
    if (glob(pattern, 0, NULL, &found) == 0 && found.gl_pathc)
        snprintf(sensors[i], sizeof sensors[i], "%s", found.gl_pathv[0]);
    globfree(&found);
}
void gt_detect(void) {
    sensor_path(0, "/sys/devices/system/cpu/cpufreq/policy*/scaling_cur_freq");
    glob_t adapters = {0};
    if (glob("/sys/class/drm/card[0-9]*/device/vendor", 0, NULL, &adapters) == 0 && adapters.gl_pathc) {
        char *vendor = adapters.gl_pathv[0];
        size_t prefix = (size_t)(strrchr(vendor, '/') - vendor);
        const char *suffix[] = {"gpu_busy_percent", "hwmon/hwmon*/temp1_input", "mem_info_vram_used", "mem_info_vram_total"};
        for (int i = 0; i < 4; ++i) {
            char pattern[512];
            int n = snprintf(pattern, sizeof pattern, "%.*s/%s", (int)prefix, vendor, suffix[i]);
            if (n > 0 && n < (int)sizeof pattern) sensor_path(i + 2, pattern);
        }
    }
    globfree(&adapters);
    glob_t found = {0};
    if (glob("/sys/class/hwmon/hwmon*/name", 0, NULL, &found) == 0) {
        for (size_t i = 0; i < found.gl_pathc; ++i) {
            FILE *f = fopen(found.gl_pathv[i], "r");
            char name[64] = "";
            if (f) { if (!fgets(name, sizeof name, f)) name[0] = 0; fclose(f); }
            if (!strcmp(name, "coretemp\n") || !strcmp(name, "k10temp\n") || !strcmp(name, "zenpower\n")) {
                char *end = strrchr(found.gl_pathv[i], '/');
                snprintf(sensors[1], sizeof sensors[1], "%.*s/temp1_input", (int)(end-found.gl_pathv[i]), found.gl_pathv[i]);
                break;
            }
        }
    }
    globfree(&found);
}
double gt_sensor(int32_t i) {
    if (i < 0 || i >= 6 || !sensors[i][0]) return -1;
    FILE *f = fopen(sensors[i], "r");
    if (!f) return -1;
    double n;
    int ok = fscanf(f, "%lf", &n);
    fclose(f);
    return ok == 1 && isfinite(n) ? n : -1;
}

#include <time.h>
#include <unistd.h>
typedef struct { unsigned major, minor; unsigned long long ms; } disk_counter;
static disk_counter disks[256];
static unsigned disk_count;
static unsigned long long swap_in, swap_out;
static double last_time, rates[3] = {-1, -1, -1};
static int swap_valid;
void gt_activity(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    double now = ts.tv_sec + ts.tv_nsec / 1e9, elapsed = now - last_time;
    FILE *f = fopen("/proc/vmstat", "r");
    char line[512], key[64];
    unsigned long long in = 0, out = 0, value;
    int flags = 0;
    rates[0] = rates[1] = rates[2] = -1;
    if (f) {
        while (fgets(line, sizeof line, f)) {
            if (sscanf(line, "%63s %llu", key, &value) != 2) continue;
            if (!strcmp(key, "pswpin")) { in = value; flags |= 1; }
            if (!strcmp(key, "pswpout")) { out = value; flags |= 2; }
        }
        fclose(f);
    }
    long page = sysconf(_SC_PAGESIZE);
    if (flags == 3 && swap_valid && elapsed > 0 && page > 0 && in >= swap_in && out >= swap_out) {
        rates[0] = (in - swap_in) * (double)page / elapsed;
        rates[1] = (out - swap_out) * (double)page / elapsed;
    }
    swap_valid = flags == 3; swap_in = in; swap_out = out;
    f = fopen("/proc/diskstats", "r");
    disk_counter next[256]; unsigned count = 0;
    while (f && count < 256 && fgets(line, sizeof line, f)) {
        unsigned major, minor;
        char name[128], device[256];
        unsigned long long ms;
        if (sscanf(line, "%u %u %127s %*s %*s %*s %*s %*s %*s %*s %*s %*s %llu",
                   &major, &minor, name, &ms) != 4) continue;
        snprintf(device, sizeof device, "/sys/block/%s/device", name);
        if (access(device, F_OK)) continue;
        for (unsigned j = 0; j < disk_count; ++j) {
            if (disks[j].major == major && disks[j].minor == minor && ms >= disks[j].ms && elapsed > 0) {
                double busy = fmin(100., (ms - disks[j].ms) / (elapsed * 10.));
                rates[2] = fmax(rates[2], busy);
                break;
            }
        }
        next[count++] = (disk_counter){major, minor, ms};
    }
    if (f) fclose(f);
    memcpy(disks, next, count * sizeof *next); disk_count = count; last_time = now;
}
double gt_rate(int32_t i) { return i >= 0 && i < 3 ? rates[i] : -1; }
