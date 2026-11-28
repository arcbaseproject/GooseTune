#define _GNU_SOURCE
#include <assert.h>
#include "../native/commands.c"
int main(void) {
    bytes empty = {(uint8_t *)"", 0}, profile = {(uint8_t *)"Balanced", 8};
    assert(gt_command(-1, empty, empty, empty) < 0);
    assert(gt_command(1, profile, empty, empty) == 1);
    int state;
    do { usleep(10000); state = gt_command_poll(); } while (state == 1);
    assert(state == 2);
    uint8_t output[256];
    assert(gt_report(0, (bytes){output, sizeof output}) > 0);
}
