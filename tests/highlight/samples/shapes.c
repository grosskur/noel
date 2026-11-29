/* A sample for the C indentation rules: GNU style, as Emacs 30.1's
   c-mode indents it.  */

#include <stdio.h>
#include <stdlib.h>

#define MAX(a, b) ((a) > (b) ? (a) : (b))
#define LONG_MACRO(x)                           \
  do {                                          \
    foo (x);                                    \
  } while (0)

struct point
{
  int x;
  int y;
};

enum color
  {
    RED,
    GREEN = 2,
    BLUE
  };

typedef struct
{
  const char *name;
  struct point origin;
} shape;

static const int table[] = {
  1, 2, 3,
  4, 5, 6,
};

static int
compute (int a, int b,
         int c)
{
  int total = 0;
  if (a > b)
    {
      total = a;
    }
  else if (b > c)
    total = b;
  else
    {
      total = c;
    }
  for (int i = 0; i < a; i++)
    {
      total += i;
      if (total > 100)
        break;
    }
  while (total > 0)
    total--;
  do
    {
      total++;
    }
  while (total < 10);
  switch (total)
    {
    case 0:
      return -1;
    case 1:
    case 2:
      {
        int z = total * 2;
        return z;
      }
    default:
      break;
    }
  total = compute_something_long (a, b)
    + compute_something_else (c);
 label:
  if (total < 0)
    goto label;
  return total;
}

int
main (int argc, char **argv)
{
  shape s = { "square", { 1, 2 } };
  struct point p = {
    .x = 1,
    .y = 2,
  };
  /* A comment
     that spans lines. */
  printf ("%s %d %d\n",
          s.name, p.x,
          p.y);
  return compute (argc,
                  argc + 1,
                  argc + 2);
}


static int
more (int a, int b, int x, int i, int alpha, int beta)
{
  if (a)
    {
      if (b)
        {
        inner:
          foo ();
        }
    }
  x = foo (
           a,
           b
           );
  if (alpha
      && beta)
    gamma ();
  for (i = 0;
       i < 10;
       i++)
    foo ();
  struct s2 {
    int a;
  };
  static const struct s2 v[] = {
    { 1 },
    {
      2
    },
  };
#ifdef X
  y = 1;
#endif
  /*
   * Star comment.
   */
  if (a)
    {
    }
  else if (b)
    {
    }
  else
    foo ();
  return x
    ? 1
    : 2;
}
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

#if defined(DEBUG) && !defined NDEBUG
#define CHECKED 1
#elif defined (TRACE)
#define CHECKED 0
#endif

/* int commented(void) { } */
#include "point.h"

/* Add two numbers. */
static int
add (int a, int b)
{
  return a + b;
}

struct point { int x, y; };

int
main (void)
{
  char c = '(';
  printf ("%d\n", add (1, (2)));  // )
  return 0;
}
