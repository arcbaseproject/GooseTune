#define _GNU_SOURCE
#include <assert.h>
#include "../native/metrics.c"
int main(void) {
    char data[] = "SwapFree: 200 kB\nBuffers: 20 kB\nSwapTotal: 1200 kB\nHugePages_Total: 4\n";
    FILE *f = fmemopen(data, strlen(data), "r");
    memory(f); fclose(f);
    assert(gt_metric(0) == 1024000 && gt_metric(2) == 20480);
    assert(gt_metric(3) == 4 && gt_metric(4) == -1);
    char psi[] = "some avg10=2.40 avg60=0.80 avg300=0.16 total=20000\n";
    f = fmemopen(psi, strlen(psi), "r");
    assert(pressure(f) == 2.40); fclose(f);
    assert(pressure(NULL) == -1);
    return 0;
}
