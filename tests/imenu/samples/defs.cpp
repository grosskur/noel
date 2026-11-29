// What c++-ts-mode's index holds, and what it leaves out.
#include <string>

#define LIMIT 10

int counter = 0;
static const char *names[] = {"a", "b"};
int *lookup (const char *name);
void (*handler) (int);
void report (int level);
extern int shared, other;

struct Point
{
  int x, y;
  int sum () const { return x + y; }
};

struct Node;
enum Color { Red, Green };
enum class Mode : int { Fast, Slow };
union Value { int i; float f; };

struct { int a; } anonymous_holder;
typedef struct Pair { int first, second; } Pair;

template <typename T>
struct Box
{
  T value;
};

class Shape
{
public:
  Shape () {}
  ~Shape () {}
  virtual double area () const { return 0; }
  bool operator== (const Shape &other) const { return this == &other; }
  operator bool () const { return true; }
  static Shape *make ();

  class Inner
  {
    void poke () {}
  };

private:
  int id_;
};

class Later;

Shape *
Shape::make ()
{
  return new Shape;
}

template <typename T>
T
largest (T a, T b)
{
  auto pick = [] (T x, T y) { return x > y ? x : y; };
  return pick (a, b);
}

namespace geo
{
  int scale = 2;
  struct Size { int w, h; };
  enum Unit { Inch, Meter };

  class Grid
  {
    int cells () { return 0; }
  };

  double
  area (Size s)
  {
    struct Local { int n; };
    return s.w * s.h;
  }

  namespace detail
  {
    void helper () {}
  }
}

extern "C"
{
  int c_value;
  void c_call (void) {}
}

int
main ()
{
  return 0;
}
