/* wordcount.c: count the words in the files given as arguments */
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#define WORD_MAX  16
#define BUCKETS   65536
#define NODES_MAX 65536
#define is_letter(c) (((c) | 32u) - 'a' < 26u)
typedef struct Node {
    char         word[WORD_MAX];
    struct Node *next;
    uint32_t     count;
} Node;

static Node    *table[BUCKETS];
static char     buf[65536];
static Node     nodes[NODES_MAX], *order[NODES_MAX], *spare[NODES_MAX];
static uint32_t node_count;

static uint32_t bucket_of(const char *s, uint32_t len) {
    uint32_t h = 5381;
    for (uint32_t i = 0; i < len; i++)
        h = h * 65599 + (uint8_t)s[i];
    return h % BUCKETS;
}

static int same(const char *a, const char *b, uint32_t len) {
    for (uint32_t i = 0; i < len; i++)
        if (a[i] != b[i]) return 0;
    return a[len] == '\0';
}

static Node *find(uint32_t b, const char *s, uint32_t len) {
    Node *n = table[b];
    while (n != NULL) {
        if (n->word[0] == s[0] && same(n->word, s, len))
            return n;
        n = n->next;
    }
    return NULL;
}

static Node *add(uint32_t b, const char *s, uint32_t len) {
    Node *n = &nodes[node_count++];
    n->next = table[b];
    for (uint32_t i = 0; i < len; i++)
        n->word[i] = s[i];
    n->word[len] = '\0';
    n->count = 0;
    table[b] = n;
    return n;
}

static void count_word(const char *s, uint32_t len) {
    if (len > WORD_MAX)
        len = WORD_MAX;
    uint32_t b = bucket_of(s, len);
    Node *n = find(b, s, len);
    if (n == NULL)
        n = add(b, s, len);
    n->count++;
}

static void count_file(FILE *f) {
    size_t got;
    while ((got = fread(buf, 1, sizeof buf, f)) > 0) {
        size_t i = 0;
        while (i < got) {
            while (i < got && !is_letter(buf[i])) i++;
            size_t start = i;
            while (i < got && is_letter(buf[i])) i++;
            if (i > start)
                count_word(buf + start, (uint32_t)(i - start));
        }
    }
}

static void sort(Node **a, Node **tmp, uint32_t n) {
    if (n < 2) return;
    uint32_t m = n / 2, i = 0, j = m, k = 0;
    sort(a, tmp, m);
    sort(a + m, tmp, n - m);
    while (k < n)
        tmp[k++] = j == n || (i < m && a[i]->count >= a[j]->count) ? a[i++] : a[j++];
    memcpy(a, tmp, n * sizeof *a);
}

static void report(uint32_t top) {
    for (uint32_t i = 0; i < node_count; i++) order[i] = &nodes[i];
    sort(order, spare, node_count);
    for (uint32_t i = 0; i < top && i < node_count; i++)
        printf("%8u %.16s\n", order[i]->count, order[i]->word);
}

int main(int argc, char **argv) {
    for (int a = 1; a < argc; a++) {
        FILE *f = fopen(argv[a], "rb");
        if (f == NULL) return 1;
        count_file(f);
        fclose(f);
        report(20);
    }
    return 0;
}
