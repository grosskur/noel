#include <stdio.h>

int proto(void);
static int gnu_style (int a)
{
  return a;
}

int
next_line (void)
{
  return 0;
}

static char *
ptr_ret (void)
{
  return 0;
}

int (*fp_ret (int x)) (int)
{
  return 0;
}

main()
{
}

int
knr (a, b)
     int a;
     int b;
{
  return a + b;
}

TAILQ_HEAD(listhead, entry) head;
DEFINE_THING(foo)
int after_macro(void) { return 0; }

static inline int __attribute__((unused)) attr_fn(void) { return 0; }

void cb_param(void (*cb)(int), int x) {
}

  int indented(void) {
  }

#if 0
int in_if0(void) { return 0; }
#endif

struct S {
  int a;
};

struct T
{
  int b;
};

typedef struct U {
  int c;
} U;

struct V v = { 0 };
struct W *make_w(void) { return 0; }

/* int in_comment(void) { return 0; } */
int multi(int a,
          int b)
{
  return 0;
}
int ünï(void) { return 0; }
