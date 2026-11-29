# py comment
import os

def add(a, b):
    """Doc string here.  Two sentences."""
    if a > 0:
        return a + b
    elif a < 0:
        x = [1, 2,
             3]
        return x[0]
    else:
        for i in range(3):
            print(i, "s (x) t")
    return b


class Thing:
    # Method comment.  More.
    def method(self, x):
        d = {"k": [x, ")"]}
        while x:
            x -= 1
        return d

y = add(1, 2)
