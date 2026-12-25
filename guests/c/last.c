/* A program without the C library: its last function is also the last one of
   the module. */

volatile int sink;

__attribute__((noinline)) static int first(int value) { return value + 1; }

void _start(void) {
    int result = first(4);
    sink = result;
}
