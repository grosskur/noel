"""Writes generated.jsonl: random Emacs regexps over the constructs gmacs
supports, with random texts (design §24.2). Deterministic; rerun only to
change the corpus, then record it with `just regex-oracle`."""
import json
import random

rng = random.Random(20261026)
ATOMS = ["a", "b", "c", "A", " ", "_", "-", ".", "[ab]", "[^a]", "[a-c]", "[[:alpha:]]",
         "[[:space:]]", "[[:upper:]]", r"\w", r"\W", r"\sw", r"\s-", r"\S-", r"\s_", r"\s.",
         "x", r"\.", r"\*", "[]a]", "[a-]"]
QUANT = ["*", "+", "?", "*?", "+?", "??", r"\{2\}", r"\{1,2\}", r"\{,2\}", r"\{1,\}"]

def expr(depth):
    parts = []
    for _ in range(rng.randint(1, 3)):
        r = rng.random()
        if r < 0.15 and depth < 2:
            inner = expr(depth + 1)
            atom = (r"\(?:" if rng.random() < 0.3 else r"\(") + inner + r"\)"
        else:
            atom = rng.choice(ATOMS)
        if rng.random() < 0.4:
            atom += rng.choice(QUANT)
        parts.append(atom)
    s = "".join(parts)
    if rng.random() < 0.2:
        s += r"\|" + expr(depth + 1)
    return s

def pattern():
    s = expr(0)
    if rng.random() < 0.15:
        s = "^" + s
    if rng.random() < 0.15:
        s += "$"
    if rng.random() < 0.05:
        s = r"\`" + s
    if rng.random() < 0.05:
        s += r"\'"
    return s

def text():
    return "".join(rng.choice("abcA _-.x\n") for _ in range(rng.randint(0, 24)))

with open("tests/regex/generated.jsonl", "w") as f:
    for _ in range(400):
        f.write(json.dumps({"re": pattern(), "text": text(), "fold": rng.random() < 0.3}) + "\n")
