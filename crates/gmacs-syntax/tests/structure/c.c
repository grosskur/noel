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
