import React, { useCallback, useEffect, useMemo, useState } from "react";
import type { ChangeEvent, FormEvent } from "react";
import { fetchTasks, saveTask } from "../api/tasks";
import styles from "./TaskList.module.css";

export interface Task {
  id: number;
  title: string;
  done: boolean;
  tags: string[];
}

type Filter = "all" | "open" | "done";

interface TaskListProps {
  projectId: string;
  initialFilter?: Filter;
  onSelect?: (task: Task) => void;
}

const FILTERS: Filter[] = ["all", "open", "done"];

function matches(task: Task, filter: Filter, query: string): boolean {
  if (filter === "open" && task.done) return false;
  if (filter === "done" && !task.done) return false;
  const q = query.trim().toLowerCase();
  return q === "" || task.title.toLowerCase().includes(q);
}

// Shows a project's tasks with a filter bar and an add form.
export function TaskList({ projectId, initialFilter = "all", onSelect }: TaskListProps) {
  const [tasks, setTasks] = useState<Task[]>([]);
  const [filter, setFilter] = useState<Filter>(initialFilter);
  const [query, setQuery] = useState("");
  const [draft, setDraft] = useState("");
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let cancelled = false;
    fetchTasks(projectId)
      .then((ts) => {
        if (!cancelled) setTasks(ts);
      })
      .catch((e: Error) => setError(e.message));
    return () => {
      cancelled = true;
    };
  }, [projectId]);

  const visible = useMemo(
    () => tasks.filter((t) => matches(t, filter, query)),
    [tasks, filter, query],
  );

  const toggle = useCallback(async (task: Task) => {
    const updated = { ...task, done: !task.done };
    setTasks((ts) => ts.map((t) => (t.id === task.id ? updated : t)));
    await saveTask(projectId, updated);
  }, [projectId]);

  const onSubmit = async (e: FormEvent<HTMLFormElement>) => {
    e.preventDefault();
    if (draft.trim().length === 0) {
      return;
    }
    const task = await saveTask(projectId, { id: 0, title: draft, done: false, tags: [] });
    setTasks([...tasks, task]);
    setDraft("");
  };

  const remaining = tasks.filter((t) => !t.done).length;

  return (
    <section className={styles.list} aria-label="Tasks">
      <header className={styles.header}>
        <h2>Tasks</h2>
        <span className={styles.count}>{remaining} left</span>
      </header>
      {error && <p className={styles.error} role="alert">{error}</p>}
      <nav>
        {FILTERS.map((f) => (
          <button
            key={f}
            type="button"
            className={f === filter ? styles.active : undefined}
            onClick={() => setFilter(f)}
          >
            {f}
          </button>
        ))}
        <input
          type="search"
          value={query}
          placeholder="Search"
          onChange={(e: ChangeEvent<HTMLInputElement>) => setQuery(e.target.value)}
        />
      </nav>
      <ul>
        {visible.map((task) => (
          <li key={task.id} onClick={() => onSelect?.(task)}>
            <label>
              <input type="checkbox" checked={task.done} onChange={() => toggle(task)} />
              {task.title}
            </label>
            {task.tags.length > 0 && (
              <TagList tags={task.tags} />
            )}
          </li>
        ))}
      </ul>
      <form onSubmit={onSubmit}>
        <input value={draft} onChange={(e) => setDraft(e.target.value)} />
        <button type="submit" disabled={!draft}>Add</button>
      </form>
    </section>
  );
}

function TagList({ tags }: { tags: string[] }) {
  return (
    <span className={styles.tags}>
      {tags.map((tag) => <em key={tag}>#{tag}</em>)}
    </span>
  );
}

export default TaskList;
