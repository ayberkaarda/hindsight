/* Places that a debugger easily confuses: fields that share bytes, names that
   hide each other, names that differ only in underscores, and places that are
   used again by the next call. */

volatile int sink;

struct counter {
    int __count;
    int count;
    unsigned low : 3;
    unsigned high : 5;
    int *link;
    int table[3];
};

__attribute__((noinline)) static void stop(void) { sink++; }

__attribute__((noinline)) static int again(int start) {
    int own = start;
    stop();
    own += 2;
    return own;
}

int main(void) {
    int value = 11;
    int *pointer = &value;
    int **far = &pointer;
    struct counter counter = {9, 7, 1, 2, &value, {4, 5, 6}};
    struct counter *here = &counter;
    counter.low = 5;
    counter.high = 6;
    {
        int value = 4;
        stop();
        value++;
        sink = value;
    }
    sink = again(1) + again(2);
    return sink + **far + here->count - counter.table[1] == 0;
}
