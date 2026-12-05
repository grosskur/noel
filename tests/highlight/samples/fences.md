# Queue service

The service reads jobs from a queue and runs them. This page shows the
same small job in each language a client can be written in.

## Configuration

```toml
# The queue to read from.
[queue]
name = "jobs"
limit = 32
retry.backoff = [1, 2, 4]
```

The same in YAML:

```yaml
queue:
  name: jobs
  limit: 32   # per worker
  retry:
    - 1
    - 2
```

And as JSON, for the HTTP API:

```json
{"queue": {"name": "jobs", "limit": 32, "paused": false, "owner": null}}
```

## Clients

```rust
/// Runs one job, returning how long it took.
pub fn run(job: &Job) -> Result<Duration, Error> {
    let start = Instant::now();
    job.execute()?;
    Ok(start.elapsed())
}
```

```python
class Worker:
    """Pulls jobs until told to stop."""

    def __init__(self, queue, limit=32):
        self.queue = queue
        self.limit = limit

    def run(self):
        for job in self.queue.take(self.limit):
            print(f"running {job.id}")
```

```go
// Run pulls jobs until ctx is done.
func Run(ctx context.Context, q *Queue) error {
	for {
		select {
		case <-ctx.Done():
			return ctx.Err()
		case j := <-q.Jobs:
			j.Execute()
		}
	}
}
```

```ts
interface Job {
  id: string;
  attempts: number;
}

export async function run(job: Job): Promise<void> {
  const started = Date.now();
  await job.execute();
}
```

```js
const queue = require("./queue");

function drain(q) {
  return q.take(32).map((job) => job.id);
}
```

```c
#include <stdio.h>

int run(struct job *j) {
    printf("running %d\n", j->id);
    return 0;
}
```

```sh
# Start two workers.
export QUEUE=jobs
for i in 1 2; do
    worker --queue "$QUEUE" &
done
wait
```

```gomod
module example.com/queue

go 1.22

require golang.org/x/sync v0.7.0
```

```gowork
// Workspace for local development.
go 1.22

use (
	./queue
	./worker
)

replace golang.org/x/sync v0.7.0 => ../sync
```

```java
/** Runs jobs until stopped. */
final class Worker implements Runnable {
    private static final int LIMIT = 32;

    @Override
    public void run() {
        for (Job job : queue.take(LIMIT)) {
            System.out.println("running " + job.id());
        }
    }
}
```

```cpp
/** Runs jobs until stopped. */
template <typename Job>
class Worker final : public Runner
{
public:
  void run () override
  {
    for (const auto &job : queue_.take (kLimit))
      std::printf ("running %d\n", job.id ());
  }

private:
  static constexpr int kLimit = 32;
  Queue<Job> queue_;
};
```

```cmake
# Builds the worker.
if(NOT TARGET worker)
  add_executable(worker main.c "${GEN_DIR}/jobs.c")
  set(WORKER_LIMIT 32 CACHE STRING "jobs at once\n")
endif()
```

```lua
-- Counts the jobs.
local function count(jobs, limit <const>)
  for i, job in ipairs(jobs) do
    if job.name == "done\n" then return i, nil end
  end
  return #jobs
end
```

```csharp
// Counts the jobs.
public int Count(IEnumerable<Job> jobs, int? limit = null)
{
    var done = jobs.Where(j => j.Name == "done\n").ToList();
    return limit is int n && n < done.Count ? n : done.Count;
}
```

```css
/* Card layout. */
.card > h2 {
    color: #3b82f6;
    padding: 12px 16px;
}
```

```html
<!-- Status banner -->
<section class="banner" data-ready="true">
  <h2>Queue</h2>
</section>
```

A block with no language, and one Emacs has no mode for, stay plain:

```
plain text
```

```nosuchlang
not highlighted either
```

> Quoted code is left to the quote:
>
> ```python
> x = 1
> ```
