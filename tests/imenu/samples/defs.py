"""Definitions for imenu: decorators, async, nesting."""
import functools


@functools.cache
def cached(n):
    return n


async def fetch(url):
    return url


class Outer:
    """A class with a nested class and a method with a helper."""

    class Inner:
        def inner_method(self):
            pass

    @property
    def size(self):
        return 0

    def run(self):
        def helper():
            return 1

        return helper()

    async def wait(self):
        pass


if __name__ == "__main__":
    def main():
        pass
