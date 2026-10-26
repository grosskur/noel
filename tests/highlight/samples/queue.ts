// A retrying job queue with priorities, used by the sync worker.
import { EventEmitter } from "events";
import type { Logger } from "./logger";
import * as metrics from "./metrics";

export type Priority = "low" | "normal" | "high";

export interface Job<T = unknown> {
  readonly id: string;
  priority: Priority;
  payload: T;
  attempts?: number;
  runAt: Date;
}

export enum QueueEvent {
  Enqueued = "enqueued",
  Completed = "completed",
  Failed = "failed",
}

const PRIORITY_WEIGHT: Record<Priority, number> = {
  low: 1,
  normal: 10,
  high: 100,
};

const MAX_ATTEMPTS = 5;
const BASE_DELAY_MS = 250;

/** Returns the delay before the given retry, with jitter. */
export function backoff(attempt: number, base = BASE_DELAY_MS): number {
  const exp = Math.min(2 ** attempt, 64);
  const jitter = Math.random() * base;
  return Math.round(base * exp + jitter);
}

type Handler<T> = (job: Job<T>, signal: AbortSignal) => Promise<void>;

export class JobQueue<T> extends EventEmitter {
  private readonly jobs: Job<T>[] = [];
  private running = 0;
  #stopped = false;

  constructor(
    private readonly handler: Handler<T>,
    private readonly log: Logger,
    public concurrency: number = 4,
  ) {
    super();
  }

  get size(): number {
    return this.jobs.length;
  }

  enqueue(payload: T, priority: Priority = "normal"): Job<T> {
    const job: Job<T> = {
      id: `${Date.now().toString(36)}-${this.jobs.length}`,
      priority,
      payload,
      attempts: 0,
      runAt: new Date(),
    };
    this.jobs.push(job);
    this.jobs.sort((a, b) => PRIORITY_WEIGHT[b.priority] - PRIORITY_WEIGHT[a.priority]);
    this.emit(QueueEvent.Enqueued, job);
    void this.drain();
    return job;
  }

  async drain(): Promise<void> {
    while (!this.#stopped && this.running < this.concurrency) {
      const job = this.next();
      if (job === undefined) {
        break;
      }
      this.running++;
      this.run(job).finally(() => {
        this.running--;
        void this.drain();
      });
    }
  }

  private next(): Job<T> | undefined {
    const now = Date.now();
    const i = this.jobs.findIndex((j) => j.runAt.getTime() <= now);
    return i < 0 ? undefined : this.jobs.splice(i, 1)[0];
  }

  private async run(job: Job<T>): Promise<void> {
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), 30_000);
    try {
      await this.handler(job, controller.signal);
      metrics.increment("queue.completed", { priority: job.priority });
      this.emit(QueueEvent.Completed, job);
    } catch (err: unknown) {
      const attempts = (job.attempts ?? 0) + 1;
      if (attempts >= MAX_ATTEMPTS) {
        this.log.error(`job ${job.id} failed after ${attempts} attempts`, err);
        this.emit(QueueEvent.Failed, job, err);
        return;
      }
      const delay = backoff(attempts);
      this.log.warn("retrying job %s in %dms", job.id, delay);
      this.jobs.push({ ...job, attempts, runAt: new Date(Date.now() + delay) });
    } finally {
      clearTimeout(timer);
    }
  }

  stop(): void {
    this.#stopped = true;
    this.removeAllListeners();
  }
}

export function isJob(value: unknown): value is Job {
  return (
    typeof value === "object" &&
    value !== null &&
    "id" in value &&
    "payload" in value
  );
}

export const parsePriority = (s: string): Priority | null => {
  switch (s.trim().toLowerCase()) {
    case "low":
    case "normal":
    case "high":
      return s.trim().toLowerCase() as Priority;
    default:
      return null;
  }
};

const pattern = /^job-(\d+)$/i;

export function jobNumber(id: string): number | undefined {
  const m = pattern.exec(id);
  return m ? Number.parseInt(m[1], 10) : undefined;
}

export default JobQueue;
