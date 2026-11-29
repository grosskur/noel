// cpp comment.  Two.
#include <vector>
namespace n {
  class A
    {
    public:
      int add (int a, int b)
      {
        if (a > 0)
          return a + b;
        std::vector<int> v{1, 2};
        return b;
      }
    private:
      int x_ = 0;
    };
}  // namespace n

template <typename T> T id (T t) { return t; }
