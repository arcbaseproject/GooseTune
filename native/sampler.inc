/* Included after the pinned MyGoose Linux sampler. A single request owns the
   shared snapshot until the UI has consumed it and requests another sample. */
#include <sys/mman.h>
#include <sys/socket.h>
#include <fcntl.h>

extern void gt_metrics(void), gt_activity(void), gt_detect(void);
extern double gt_metric(int32_t), gt_rate(int32_t), gt_sensor(int32_t);
typedef struct {
    double extra[8], rates[3], sensors[6];
    mon_process rows[MON_CAP];
    double metrics[MON_METRIC_COUNT];
    mon_core cores[MON_CORE_CAP];
    int core_order[MON_CORE_CAP];
    int count, slots, visible, omitted, samples, head;
    bool attempted;
    int64_t epoch;
    float latest[8];
    char host[sizeof mon_host], chip[sizeof mon_chip], os[sizeof mon_os], disk[sizeof mon_disk];
} gt_snapshot;
static gt_snapshot *gt_shared;
static double gt_extra[8], gt_rates[3], gt_sensors[6];
static bool gt_received;
double gt_live_metric(int32_t i) { return gt_received && i >= 0 && i < 8 ? gt_extra[i] : -1; }
double gt_live_rate(int32_t i) { return gt_received && i >= 0 && i < 3 ? gt_rates[i] : -1; }
double gt_live_sensor(int32_t i) { return gt_received && i >= 0 && i < 6 ? gt_sensors[i] : -1; }
static int gt_channel = -1;
static pid_t gt_collector;
static bool gt_pending;

static void gt_collect_loop(int socket) {
    gt_detect();
    char request;
    while (read(socket, &request, 1) == 1) {
        if (request == 'c') mon_enable_cores();
        mon_set_gpu_active(false);
        mon_sample();
        gt_metrics(); gt_activity();
        for (int i = 0; i < 8; ++i) gt_shared->extra[i] = gt_metric(i);
        for (int i = 0; i < 3; ++i) gt_shared->rates[i] = gt_rate(i);
        for (int i = 0; i < 6; ++i) gt_shared->sensors[i] = gt_sensor(i);
        gt_shared->count = mon_count;
        memcpy(gt_shared->rows, mon_rows, mon_count * sizeof *mon_rows);
        memcpy(gt_shared->metrics, mon_metrics, sizeof mon_metrics);
        gt_shared->metrics[MON_SELF_PID] = getppid();
        gt_shared->slots = mon_core_slots; gt_shared->visible = mon_core_visible;
        gt_shared->omitted = mon_core_dropped; gt_shared->attempted = mon_cores_attempted;
        memcpy(gt_shared->cores, mon_core_rows, sizeof mon_core_rows);
        memcpy(gt_shared->core_order, mon_core_order, sizeof mon_core_order);
        gt_shared->samples = mon_samples; gt_shared->head = mon_head; gt_shared->epoch = mon_epoch;
        for (int i = 0; i < 8; ++i)
            gt_shared->latest[i] = mon_hist[i][(mon_head + MON_HISTORY - 1) % MON_HISTORY];
        memcpy(gt_shared->host, mon_host, sizeof mon_host);
        memcpy(gt_shared->chip, mon_chip, sizeof mon_chip);
        memcpy(gt_shared->os, mon_os, sizeof mon_os);
        memcpy(gt_shared->disk, mon_disk, sizeof mon_disk);
        if (write(socket, "r", 1) != 1) break;
    }
    close(socket);
    _exit(0);
}
bool gt_sampler_open(void) {
    int pair[2];
    if (socketpair(AF_UNIX, SOCK_SEQPACKET | SOCK_CLOEXEC, 0, pair)) { perror("GooseTune sampler socket"); return false; }
    gt_shared = mmap(NULL, sizeof *gt_shared, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    if (gt_shared == MAP_FAILED) { perror("GooseTune sampler mapping"); close(pair[0]); close(pair[1]); return false; }
    gt_collector = fork();
    if (gt_collector == 0) { close(pair[0]); gt_collect_loop(pair[1]); }
    close(pair[1]);
    if (gt_collector < 0) { perror("GooseTune sampler fork"); close(pair[0]); munmap(gt_shared, sizeof *gt_shared); return false; }
    fcntl(pair[0], F_SETFL, O_NONBLOCK);
    gt_channel = pair[0];
    return true;
}
int32_t gt_sampler_take(void) {
    if (gt_channel < 0) return -1;
    if (!gt_pending) return 0;
    char ready;
    ssize_t n = read(gt_channel, &ready, 1);
    if (n < 0 && (errno == EAGAIN || errno == EINTR)) return 0;
    if (n != 1) return -1;
    gt_pending = false;
    memcpy(gt_extra, gt_shared->extra, sizeof gt_extra);
    memcpy(gt_rates, gt_shared->rates, sizeof gt_rates);
    memcpy(gt_sensors, gt_shared->sensors, sizeof gt_sensors);
    gt_received = true;
    mon_previous_count = mon_count;
    memcpy(mon_previous, mon_rows, mon_count * sizeof *mon_rows);
    mon_count = gt_shared->count;
    memcpy(mon_rows, gt_shared->rows, mon_count * sizeof *mon_rows);
    memcpy(mon_metrics, gt_shared->metrics, sizeof mon_metrics);
    mon_core_slots = gt_shared->slots; mon_core_visible = gt_shared->visible;
    mon_core_dropped = gt_shared->omitted; mon_cores_attempted = gt_shared->attempted;
    memcpy(mon_core_rows, gt_shared->cores, sizeof mon_core_rows);
    memcpy(mon_core_order, gt_shared->core_order, sizeof mon_core_order);
    mon_samples = gt_shared->samples; mon_head = gt_shared->head; mon_epoch = gt_shared->epoch;
    if (mon_samples) for (int i = 0; i < 8; ++i)
        mon_hist[i][(mon_head + MON_HISTORY - 1) % MON_HISTORY] = gt_shared->latest[i];
    memcpy(mon_host, gt_shared->host, sizeof mon_host);
    memcpy(mon_chip, gt_shared->chip, sizeof mon_chip);
    memcpy(mon_os, gt_shared->os, sizeof mon_os);
    memcpy(mon_disk, gt_shared->disk, sizeof mon_disk);
    mon_reap_file_manager();
    return 1;
}
bool gt_sampler_request(bool cores) {
    if (gt_channel < 0) return false;
    if (gt_pending) return true;
    sigset_t set, old, pending;
    sigemptyset(&set); sigaddset(&set, SIGPIPE);
    pthread_sigmask(SIG_BLOCK, &set, &old);
    sigpending(&pending);
    gt_pending = write(gt_channel, cores ? "c" : "s", 1) == 1;
    if (!gt_pending && errno == EPIPE && !sigismember(&pending, SIGPIPE)) {
        struct timespec zero = {0};
        sigtimedwait(&set, NULL, &zero);
    }
    pthread_sigmask(SIG_SETMASK, &old, NULL);
    if (!gt_pending) perror("GooseTune sampler request");
    return gt_pending;
}
void gt_sampler_close(void) {
    if (gt_channel < 0) return;
    close(gt_channel); gt_channel = -1;
    while (waitpid(gt_collector, NULL, 0) < 0 && errno == EINTR) {}
    munmap(gt_shared, sizeof *gt_shared);
}
