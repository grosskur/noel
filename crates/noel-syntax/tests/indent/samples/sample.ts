// A sample for the TypeScript indentation rules. It is dprint-clean.

import { readFile, writeFile } from "node:fs/promises";
import type { AnotherVeryLongTypeName, SomeVeryLongTypeName, YetAnotherLongTypeName } from "./types";

/**
 * A documentation comment
 * whose lines start with stars.
 */
export interface Options {
  name: string;
  retries?: number;
  // A comment inside an interface.
  callback: (error: Error | null, value?: string) => void;
}

type Status =
  | "pending-review-by-an-administrator"
  | "approved-by-an-administrator"
  | "rejected-by-an-administrator";

enum Color {
  Red = "red",
  Green = "green",
}

export class Store<T extends { id: string }> {
  private readonly items = new Map<string, T>();

  constructor(private readonly options: Options) {}

  get(id: string): T | undefined {
    return this.items.get(id);
  }

  async save(item: T, overwrite = false): Promise<void> {
    if (!overwrite && this.items.has(item.id)) {
      throw new Error(`item ${item.id} already exists in the store named ${this.options.name}`);
    } else if (this.items.size > 1000) {
      throw new Error("the store is full");
    } else {
      this.items.set(item.id, item);
    }
  }
}

function classify(status: Status, retries: number, color: Color): string {
  switch (status) {
    case "pending-review-by-an-administrator":
      return retries > 3 ? "stuck" : "waiting";
    case "approved-by-an-administrator": {
      const label = color === Color.Red ? "red" : "green";
      return label;
    }
    default:
      return "rejected";
  }
}

export async function process(
  paths: string[],
  options: Options,
  transform: (text: string) => string = (text) => text.trim(),
): Promise<number> {
  let count = 0;
  for (const path of paths) {
    const text = await readFile(path, "utf8");
    const lines = text
      .split("\n")
      .map((line) => line.trimEnd())
      .filter((line) => line.length > 0 && !line.startsWith("#") && !line.startsWith("//"));
    const message = lines.length > 100
      ? `${path} has ${lines.length} lines, which is more than the limit`
      : `${path} has ${lines.length} lines`;
    const ok = lines.length > 0 && options.retries !== undefined && options.retries > 0
      && message.length > 0;
    if (ok) {
      await writeFile(path, transform(lines.join("\n")), {
        encoding: "utf8",
        flag: "w",
      });
      count++;
    }
  }
  const summary = {
    count,
    names: paths.map((p) => {
      const parts = p.split("/");
      return parts[parts.length - 1];
    }),
  };
  options.callback(null, JSON.stringify(summary));
  return count;
}

export const longTypes: [SomeVeryLongTypeName, AnotherVeryLongTypeName, YetAnotherLongTypeName][] = [];

const template = `a template
  keeps its lines ${1 + 2}
as they are`;

export function describe(scope: { type: string; feedId?: string; labelId?: string }, read: boolean, db: Db): string {
  const label = scope.type === "feed"
    ? `feed:${scope.feedId} with a long description that does not fit`
    : scope.type === "label"
    ? `label:${scope.labelId} with a long description that does not fit either`
    : scope.type;
  const statement = read
    ? db
      .prepare("INSERT OR IGNORE INTO entry_reads (user_id, feed_id, entry_id, read_at) VALUES (?, ?, ?, ?)")
      .bind(label)
    : db.prepare("DELETE FROM entry_reads WHERE user_id = ? AND feed_id = ? AND entry_id = ? AND x").bind(label);
  return statement.run({
    label,
    options: read ? { mode: "read" } : {
      mode: "unread",
      force: true,
    },
  });
}

interface Db {
  prepare(sql: string): { bind(...args: unknown[]): { run(options: object): string } };
}
