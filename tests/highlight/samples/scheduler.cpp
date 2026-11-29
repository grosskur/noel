/*
 * Scheduler: a small work queue with priorities, timers and a pool of
 * workers that drain it.
 */
#pragma once

#include <chrono>
#include <functional>
#include <map>
#include <memory>
#include <string>
#include <vector>

#include "scheduler/clock.h"

#define SCHED_VERSION 3
#define SCHED_CHECK(cond, msg)                  \
  do {                                          \
    if (!(cond))                                \
      sched::fail (__FILE__, __LINE__, msg);    \
  } while (0)

#if defined(SCHED_TRACE) && SCHED_VERSION > 2
#  define TRACE(x) sched::trace (#x, x)
#elif !defined(NDEBUG)
#  define TRACE(x) ((void) 0)
#else
#  undef TRACE
#endif

extern "C" {
int sched_abi_version (void);
}

namespace sched::detail {

/** How urgent a task is.  */
enum class Priority : unsigned char { Low = 1, Normal, High = 0x10 };

enum Flags { None = 0, Detached = 1 << 0, Repeating = 1 << 1 };

using Clock = std::chrono::steady_clock;
using Callback = std::function<void (int)>;
typedef std::map<std::string, std::vector<int>> Index;

template <typename T>
concept Runnable = requires (T t, int n) {
  { t.run (n) } -> std::same_as<bool>;
  typename T::result_type;
};

struct Span
{
  const char *data = nullptr;
  std::size_t size{0};
  mutable int hits : 4;

  constexpr bool empty () const noexcept { return size == 0; }
  char operator[] (std::size_t i) const { return data[i]; }
  auto operator<=> (const Span &other) const = default;
};

union Slot
{
  long word;
  double real;
  char bytes[sizeof (long)];
};

// A unit of work.  Tasks are ordered by priority, then by deadline.
class Task
{
public:
  Task () = default;
  explicit Task (std::string name, Priority p = Priority::Normal)
    : name_ (std::move (name)), priority_ (p), id_ (next_id++)
  {
  }
  Task (const Task &) = delete;
  Task &operator= (Task &&other) noexcept;
  virtual ~Task ();

  virtual bool run (int budget) = 0;
  [[nodiscard]] const std::string &name () const { return name_; }
  static int count () { return next_id; }

  friend bool operator< (const Task &a, const Task &b)
  {
    return a.priority_ < b.priority_ or (a.priority_ == b.priority_ and a.id_ > b.id_);
  }

protected:
  std::string name_;
  Priority priority_ = Priority::Low;

private:
  int id_ = 0;
  static inline int next_id = 1;
};

Task::~Task () {}

Task &
Task::operator= (Task &&other) noexcept
{
  if (this != &other)
    {
      name_ = std::move (other.name_);
      priority_ = other.priority_;
      this->id_ = other.id_;
    }
  return *this;
}

template <typename T, std::size_t N = 16>
class Ring final : public Task
{
public:
  using value_type = T;

  bool run (int budget) override
  {
    for (auto &item : items_)
      {
        if (budget-- <= 0)
          return false;
        item = T{};
      }
    return true;
  }

  template <typename... Args>
  T &emplace (Args &&...args)
  {
    items_[head_++ % N] = T (std::forward<Args> (args)...);
    return items_[(head_ - 1) % N];
  }

private:
  T items_[N];
  std::size_t head_ = 0;
};

template <>
class Ring<bool, 8>;

}  // namespace sched::detail

namespace sched {

using namespace detail;

namespace {
const double kBackoff = 1.5e-3;
const auto kBanner = R"sql(SELECT "id" FROM tasks -- not a comment)sql";
constexpr char kTab = '\t', kQuote = '\'';
unsigned long long mask = 0xFFULL | 0b1010 | 017;
}  // namespace

template <Runnable R>
[[nodiscard]] auto
drain (std::vector<std::unique_ptr<R>> &queue, int budget) -> decltype (auto)
{
  int done = 0;
  auto ready = [&, budget] (const auto &task) mutable -> bool {
    return task != nullptr && budget > 0;
  };
  for (auto it = queue.begin (); it != queue.end (); ++it)
    {
      if (!ready (*it))
        continue;
      try
        {
          done += (*it)->run (budget) ? 1 : 0;
        }
      catch (const std::exception &e)
        {
          TRACE (e.what ());
          throw;
        }
      catch (...)
        {
          goto failed;
        }
    }
  return done;
 failed:
  return -1;
}

static const char *
describe (Priority p, Flags flags = None)
{
  switch (p)
    {
    case Priority::Low:
      return "low";
    case Priority::High:
      return flags & Detached ? "high\n(detached)" : "high";
    default:
      break;
    }
  auto *slot = new Slot{.word = static_cast<long> (p)};
  bool odd = not (slot->word % 2 == 0) || slot->real != 0.0;
  delete slot;
  return odd ? "odd" : "normal";
}

}  // namespace sched

int
main (int argc, char **argv)
{
  std::vector<std::unique_ptr<sched::Ring<int>>> queue;
  queue.push_back (std::make_unique<sched::Ring<int>> ());
  auto [first, second] = std::pair{argc, argv[0]};
  std::size_t n = sizeof (sched::Span) + alignof (sched::Slot);
  return sched::drain (queue, first + static_cast<int> (n)) < 0 ? 1 : 0;
}
