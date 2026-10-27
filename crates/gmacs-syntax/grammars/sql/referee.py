"""Checks SQL against the parsers of the databases it's written for:
Postgres's own (libpg_query, through pglast) and SQLite's (Python's
sqlite3), beside this vendored tree-sitter grammar. `just sql-referee`
runs it with the tree-sitter CLI and pglast on hand.

With no arguments, it checks each example in test/corpus/gmacs.txt, the
forms gmacs added to the grammar: each must parse without errors, and
Postgres or SQLite must accept it. With SQL files, it shows how each one
fares, to find what the grammar is missing."""
import os
import re
import sqlite3
import subprocess
import sys
import tempfile

import pglast

GRAMMAR = os.path.dirname(os.path.abspath(__file__))
CORPUS = os.path.join(GRAMMAR, "test", "corpus", "gmacs.txt")

# SQLite reports syntax errors with these; any other error (no such table,
# a collation it doesn't know) comes after the statement parsed.
SQLITE_SYNTAX = re.compile(r"syntax error|unrecognized token|incomplete input")
# Whitespace and comments before a statement.
LEADING = re.compile(r"(?:\s+|--[^\n]*|/\*.*?\*/)*", re.S)


def line_of(sql, offset):
    return sql.count("\n", 0, offset) + 1


def tree_sitter(paths):
    """The first error in each file, or "ok", from one run of the CLI
    (which compiles the grammar first)."""
    with tempfile.NamedTemporaryFile("w", suffix=".txt") as f:
        f.write("".join(p + "\n" for p in paths))
        f.flush()
        out = subprocess.run(
            [os.environ["TREE_SITTER"], "parse", "-q", "-p", GRAMMAR, "--paths", f.name],
            capture_output=True, text=True).stdout
    results = {p: "ok" for p in paths}
    for line in out.splitlines():
        m = re.match(r"(.*?)\s*\tParse:.*\((ERROR|MISSING)[^\[]*\[(\d+), (\d+)\]", line)
        if m:
            results[m[1]] = f"line {int(m[3]) + 1}: {m[2].lower()}"
    return results


def postgres(sql):
    try:
        pglast.parser.parse_sql(sql)
        return "ok"
    except pglast.parser.ParseError as e:
        message, offset = e.args
        return f"line {line_of(sql, offset)}: {message}"


def statements(sql):
    """`sql` split into statements, with their offsets, as SQLite's own
    sqlite3_complete splits them (a trigger's body is one statement)."""
    start, current = 0, ""
    for piece in re.split(r"(?<=;)", sql):
        current += piece
        if sqlite3.complete_statement(current):
            yield start, current
            start += len(current)
            current = ""
    if current.strip():
        yield start, current


def sqlite(sql):
    """The first syntax error SQLite finds, running each statement in turn
    in an empty database so that later ones see the tables made before."""
    db = sqlite3.connect(":memory:")
    for offset, stmt in statements(sql):
        try:
            db.executescript(stmt)
        except sqlite3.Error as e:
            if SQLITE_SYNTAX.search(str(e)):
                # SQLite doesn't say where: the line the statement starts.
                start = offset + LEADING.match(stmt).end()
                return f"line {line_of(sql, start)}: {e}"
    return "ok"


def examples():
    """(name, input) for each test in gmacs.txt."""
    text = open(CORPUS).read()
    found = re.findall(r"^=+\n(.+?)\n=+\n(.*?)\n-{3,}\n", text, re.M | re.S)
    return [(name, sql.strip() + "\n") for name, sql in found]


def show(rows):
    header = ("", "tree-sitter", "postgres", "sqlite")
    rows = [header] + [tuple(c if len(c) <= 50 else c[:47] + "..." for c in r) for r in rows]
    widths = [max(len(r[i]) for r in rows) for i in range(3)]
    for r in rows:
        print("  ".join(c.ljust(w) for c, w in zip(r, widths)) + "  " + r[3])
    sys.stdout.flush()


def main(paths):
    if paths:
        ts = tree_sitter(paths)
        rows = []
        for p in paths:
            sql = open(p).read()
            rows.append((os.path.relpath(p), ts[p], postgres(sql), sqlite(sql)))
        show(rows)
        return 0
    with tempfile.TemporaryDirectory() as tmp:
        cases = examples()
        files = []
        for i, (_, sql) in enumerate(cases):
            files.append(os.path.join(tmp, f"{i}.sql"))
            open(files[-1], "w").write(sql)
        ts = tree_sitter(files)
        rows = [(name, ts[f], postgres(sql), sqlite(sql))
                for (name, sql), f in zip(cases, files)]
    show(rows)
    bad = [r[0] for r in rows if r[1] != "ok" or (r[2] != "ok" and r[3] != "ok")]
    for name in bad:
        print(f"error: {name}: tree-sitter must parse it, and Postgres or SQLite accept it",
              file=sys.stderr)
    if not bad:
        print(f"{len(rows)} examples: each parses, and Postgres or SQLite accepts it")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
