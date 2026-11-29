"""Module doc.

if this were code:
    it is not.
"""
import os

@decorator
async def fetch(url,
                timeout=3):
    async with session(url) as s:
        data = [x
                for x in s
                if x]
        total = 1 + \
            2
    try:
        pass
    except ValueError as e:
        raise
    finally:
        done()
    return data


class A(Base):

    x = 1

    def m(self):
        # comment in m
        match self.x:
            case 1:
                return "one"
            case _:
                pass

        while True:
            break
        else:
            pass


if __name__ == "__main__":
    A().m()
z = {"k": (1,
           2)}
