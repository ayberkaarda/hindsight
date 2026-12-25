/* Values of many types, looked at in `checkpoint`. The tests of the source
   level compare what the debugger shows with this file. */

#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>

enum color { RED, GREEN = 7, BLUE = -1 };

typedef struct point {
    int x, y;
} point;

union word {
    uint32_t whole;
    uint8_t bytes[4];
};

struct drawing {
    char title[12];
    const char *author;
    point corners[2];
    enum color color;
    union word word;
    unsigned int visible : 1;
    unsigned int layer : 5;
    signed int shift : 4;
    struct drawing *parent;
    double (*measure)(const struct drawing *);
};

volatile int sink;

/* The debugger stops here and looks at the callers. */
__attribute__((noinline)) void checkpoint(int number) { sink = number; }

__attribute__((noinline)) static long long numbers(signed char small, unsigned long long large, float ratio,
                                                   bool yes, char letter) {
    long long sum = small + (long long)large;
    short values[2][3] = {{1, 2, 3}, {-4, -5, -6}};
    volatile double half = ratio / 2;
    checkpoint(1);
    sink = values[yes][letter & 1] + (int)half;
    return sum;
}

static inline int length_of(const char *text) {
    int length = 0;
    while (text[length]) length++;
    checkpoint(2);
    return length;
}

__attribute__((noinline)) static double measure(const struct drawing *drawing) {
    double width = drawing->corners[1].x - drawing->corners[0].x;
    int letters = length_of(drawing->title);
    for (int round = 0; round < 2; round++) {
        int round = 40;
        sink = round;
        checkpoint(3);
    }
    return width * letters;
}

int main(void) {
    struct drawing parent = {.title = "street", .author = "nobody", .color = BLUE};
    struct drawing drawing = {
        .title = "house",
        .author = "someone",
        .corners = {{-3, 9}, {5, 1}},
        .color = GREEN,
        .word = {.whole = 0x01020304},
        .visible = 1,
        .layer = 19,
        .shift = -2,
        .parent = &parent,
        .measure = measure,
    };
    volatile signed char small = -5;
    long long sum = numbers(small, 1ull << 40, 0.5f, true, 'A');
    printf("%lld %g\n", sum, drawing.measure(&drawing));
    return 0;
}
