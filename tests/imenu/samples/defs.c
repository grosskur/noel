#include <stdio.h>

#define MAX(a, b) ((a) > (b) ? (a) : (b))

struct node;

struct list {
	struct node *head;
};

typedef struct pair {
	int a, b;
} pair_t;

static int helper(int x);

static int
helper(int x)
{
	return x;
}

char *basename(char *path) {
	return path;
}

int (*pick(int n))(int) {
	return 0;
}

#ifdef DEBUG
void trace(const char *msg) {
	puts(msg);
}
#endif

/* int commented(void) { } */
