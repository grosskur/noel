/* block comment.  Two.  */
#include <stdio.h>
#define MAX(a, b) ((a) > (b) ? (a) : (b))

struct point {
    int x;
    int y;
};

int add(int a, int b) {
    if (a > 0) {
        return a + b;
    }
    for (int i = 0; i < 3; i++)
        printf("%d. x\n", i);
    // line comment
    return b;
}

int z = 3;
