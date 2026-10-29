import os

# A helper.
def helper(a, b):
    "Docstring with ( paren."
    return (a + b) * [1, 2][0]


class Thing:
    # Method comment.
    def method(self, x):
        d = {"k": [x, ")"]}
        return d


def last():
    pass
