/* Cases in which a debugger easily shows a wrong value. The tests of the source
   level compare what it shows with this file. */

#include <stdio.h>

volatile int sink;

/* The debugger stops here and looks at the callers. */
__attribute__((noinline)) void checkpoint(int number) { sink = number; }

#include "other/corners.c"

enum sign { MINUS = -1, NONE, PLUS };
enum fixed : signed char { SMALL = 1, LARGE = 100 };

struct bits {
    unsigned first : 3;
    signed second : 5;
    enum sign sign : 3;
    unsigned long long wide : 40;
};

struct large {
    int values[8];
};

__attribute__((noinline)) static int number(int value) {
    sink = value;
    return sink;
}

__attribute__((noinline)) static int numbers(void) {
    int table[3][4];
    for (int i = 0; i < 12; i++) table[i / 4][i % 4] = i * 10;
    struct bits bits = {5, -3, MINUS, 0x1234567890};
    enum fixed fixed = (enum fixed)-7;
    unsigned char byte = 200;
    char letters[3] = {'a', 'b', 'c'};
    checkpoint(1);
    sink = letters[1] + byte + fixed;
    return table[1][2] + (int)bits.first + bits.second + bits.sign + (int)bits.wide;
}

/* Nothing has a value in `checkpoint` before its declaration is complete. */
__attribute__((noinline)) static int order(int count) {
    int value = 11;
    int sum =
        twice(count);
    {
        checkpoint(2);
        int value = number(count) + 1;
        checkpoint(3);
        sum += number(value);
    }
    return sum + value;
}

/* With optimisation the variables take turns in the same place. */
__attribute__((noinline)) static int turns(int count) {
    int first = number(count) * 3;
    checkpoint(first);
    int second = number(count + 100) ^ first;
    checkpoint(second);
    int third = number(second * 7);
    checkpoint(third);
    return third;
}

__attribute__((noinline)) static void fill(int *values, int count, int start) {
    for (int i = 0; i < count; i++) values[i] = start + i;
}

__attribute__((noinline)) static int blocks(int count) {
    int sum = 0;
    {
        int one[4];
        fill(one, 4, count);
        sum += one[count];
    }
    {
        int two[4];
        checkpoint(4);
        fill(two, 4, count + 1000);
        checkpoint(5);
        sum += two[count];
    }
    return sum;
}

__attribute__((noinline)) static int copied(struct large large, int index) {
    checkpoint(6);
    return large.values[index];
}

__attribute__((noinline)) static int again(int depth) {
    int below = 0;
    if (depth > 0) below = again(depth - 1);
    checkpoint(7);
    return below + depth;
}

int main(void) {
    int sum = numbers() + order(3) + turns(5) + blocks(1);
    struct large large = {{1, 2, 3, 4, 5, 6, 7, 8}};
    sum += copied(large, 2) + again(2);
    printf("%d\n", sum);
    return 0;
}
