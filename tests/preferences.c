#include <assert.h>
#include <stdlib.h>
#include <unistd.h>
#include "../native/preferences.c"
int main(void) {
    assert(gt_load() == 0);
    for (int i = 0; i < 256; ++i) { assert(gt_save(i)); assert(gt_load() == i); }
    assert(!gt_save(256));
    return 0;
}
