/* Asks for the time a million times, at different depths of calls. It
   measures how fast the timeline is with many events. */

#include <stdio.h>
#include <time.h>

static long long walk(unsigned depth) {
    if (depth > 0) return walk(depth - 1) + 1;
    struct timespec now;
    clock_gettime(CLOCK_MONOTONIC, &now);
    return now.tv_nsec & 1;
}

int main(void) {
    long long sum = 0;
    for (unsigned round = 0; round < 1000000; round++) {
        /* The depth rises and falls slowly, with a quick change on top. */
        unsigned slow = round / 5000 % 100;
        sum += walk((slow < 50 ? slow : 100 - slow) + round % 7);
    }
    printf("%lld\n", sum);
    return 0;
}
