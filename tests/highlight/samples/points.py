"""Module doc."""
import os.path as osp
from typing import Optional, List
x: Optional[int] = None
count = 0
CONST = 0x1F + 1.5e3 + 2j

@app.route("/x", methods=["GET"])
def view(a, b=1, *args, c: int = 2, **kwargs) -> List[str]:
    """Function doc."""
    global count
    nonlocal_thing = lambda y, z=3: y + z
    if (n := len(a)) > 10:
        print(f"{n!r:>10} {a['k']}", sep="")
    try:
        pass
    except (KeyError, ValueError) as e:
        raise RuntimeError("bad") from e
    with open(osp.join("a", "b")) as fh, open("c") as g:
        data = fh.read()
    assert data, "empty"
    del data
    result = [i * 2 for i in range(3) if i]
    pairs = {k: v for k, v in kwargs.items()}
    s = {1, 2}
    b = b"bytes" + rb"raw"
    return isinstance(x, int) and not hasattr(x, "y") or x is None


class Point(Base, metaclass=Meta):
    """Class doc."""
    x: int
    y: int = 0

    async def go(self, other: "Point") -> None:
        await other.go(self)
        async for item in self.items():
            yield item
        async with lock:
            self.x += other.x

    @property
    def norm(self):
        return (self.x ** 2 + self.y ** 2) ** 0.5

match command.split():
    case [action, obj]:
        pass
    case Point(x=0, y=0):
        pass
    case _:
        pass
