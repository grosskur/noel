// A sample for the TSX indentation rules. It is dprint-clean.

import { useState } from "react";

interface Item {
  id: string;
  title: string;
  done: boolean;
}

export function TodoList({ items, onToggle }: { items: Item[]; onToggle: (id: string) => void }) {
  const [filter, setFilter] = useState<"all" | "open">("all");
  const visible = items.filter((item) => filter === "all" || !item.done);
  return (
    <section className="todo-list">
      <header>
        <h1>Things to do</h1>
        <button
          type="button"
          className="filter-button"
          onClick={() => {
            setFilter(filter === "all" ? "open" : "all");
          }}
        >
          Show {filter === "all" ? "open items only" : "every item"}
        </button>
      </header>
      {visible.length === 0
        ? <p className="empty">Nothing here.</p>
        : (
          <ul>
            {visible.map((item) => (
              <li key={item.id}>
                <label>
                  <input type="checkbox" checked={item.done} onChange={() => onToggle(item.id)} />
                  {item.title}
                </label>
              </li>
            ))}
          </ul>
        )}
      <footer>
        {visible.length} of {items.length}{" "}
        items are shown, and the rest are hidden by the filter above, so change the filter to see the rest of the items
        that are on the list but hidden from view.
      </footer>
    </section>
  );
}
