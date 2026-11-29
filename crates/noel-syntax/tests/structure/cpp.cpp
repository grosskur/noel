#include <vector>

#define AREA(w, h) ((w) * (h))

namespace geo {

/* A point. */
template <typename T>
struct Point { T x, y; };

class Shape
{
public:
  virtual double area () const = 0;
  std::vector<Point<int>> corners;
};

enum Kind { Round, Flat };

#ifdef GEO_DEBUG
static int calls;
#endif

int
scale (int a, int b)
{
  char c = '<';
  const char *raw = R"(a (b)";
  auto f = [&] (int n) { return n * (a + b); };
  return f (std::max<int> (a, 2));  // )
}

}  // namespace geo
