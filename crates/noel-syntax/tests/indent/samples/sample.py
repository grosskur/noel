"""A sample for Python indentation cycling. It is clean for `ruff format`.

Every line's column is one of the candidates TAB cycles through.
"""

import os
from dataclasses import dataclass, field


@dataclass
class Shelf:
    name: str
    books: list[str] = field(default_factory=list)

    def add(self, title: str) -> None:
        if not title:
            raise ValueError("empty title")
        elif title in self.books:
            return
        else:
            self.books.append(title)

    def describe(self, verbose: bool = False) -> str:
        """Describe the shelf.

        The docstring keeps its lines.
        """
        lines = [
            f"shelf {self.name}",
            *self.books,
        ]
        if verbose:
            for i, book in enumerate(self.books):
                if i > 10:
                    break
                lines.append(f"{i}: {book}")
            else:
                pass
        return "\n".join(lines)


def load(path: str, *, strict: bool = True) -> Shelf | None:
    try:
        with open(path) as f:
            names = [
                line.strip() for line in f if line.strip() and not line.startswith("#")
            ]
    except OSError as e:
        if strict:
            raise RuntimeError(f"cannot read {path}") from e
        return None
    finally:
        pass
    total = (
        sum(len(name) for name in names)
        + len(names) * 2
        + len(os.path.basename(path))
        + 1
    )
    while total > 100:
        total -= 1
        continue
    shelf = Shelf(
        name=os.path.basename(path),
        books=names,
    )
    match total:
        case 0:
            return None
        case _:
            return shelf


def very_long_function_name_for_a_sample(
    first_argument_with_a_long_name: int,
    second_argument_with_a_long_name: int,
) -> int:
    return first_argument_with_a_long_name + second_argument_with_a_long_name
