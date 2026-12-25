/* A small ledger with a planted memory bug: one label is longer than its
   field. The write that damages the list happens long before the crash.
   README.md shows how to find it backwards. */

#include <stdio.h>
#include <stdlib.h>

struct account {
    char label[12];
    struct account *next;
    long long balance;
};

static struct account *first;

static void set_label(struct account *account, const char *text) {
    int i = 0;
    while (text[i]) {
        account->label[i] = text[i];
        i++;
    }
    account->label[i] = 0;
}

static struct account *open_account(const char *text) {
    struct account *account = calloc(1, sizeof *account);
    if (!account) abort();
    account->next = first;
    first = account;
    set_label(account, text);
    return account;
}

/* The largest difference between two neighbours in the list. */
static long long largest_gap(void) {
    long long largest = 0;
    for (struct account *account = first; account && account->next; account = account->next) {
        long long gap = llabs(account->balance - account->next->balance);
        if (gap > largest) largest = gap;
    }
    return largest;
}

static void book(struct account *from, struct account *to, long long amount) {
    from->balance -= amount;
    to->balance += amount;
}

int main(void) {
    struct account *cash = open_account("cash");
    struct account *rent = open_account("rent");
    /* 16 letters */
    struct account *travel = open_account("travel expenses!");
    struct account *food = open_account("food");

    unsigned random = 1;
    for (int day = 0; day < 200000; day++) {
        random = random * 1103515245 + 12345;
        long long amount = random >> 20;
        switch (random >> 16 & 3) {
        case 0: book(cash, rent, amount); break;
        case 1: book(cash, food, amount); break;
        case 2: book(cash, travel, amount); break;
        default: book(food, cash, amount / 2); break;
        }
    }
    printf("largest gap: %lld\n", largest_gap());
    return 0;
}
