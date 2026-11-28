#include <assert.h>
#include "../native/benchmark.c"
int main(void) {
    unsigned char text[384];
    for (int k = 0; k < 4; ++k) {
        assert(gt_bench(k) && !gt_bench(k));
        int iterations = 0;
        while (!gt_bench_result((bytes){text, sizeof text})) {
            assert(++iterations < 1000);
            struct timespec delay = {0, 10000000};
            nanosleep(&delay, NULL);
        }
        assert(strstr((char *)text, "Previous: No result"));
    }
    assert(gt_bench(3));
    gt_cancel();
    gt_bench_stop();
    return 0;
}
