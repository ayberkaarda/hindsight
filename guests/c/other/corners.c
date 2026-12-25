/* The same name as the file that includes it. */
__attribute__((noinline)) static int twice(int value) {
    int result = value * 2;
    checkpoint(8);
    return result;
}
