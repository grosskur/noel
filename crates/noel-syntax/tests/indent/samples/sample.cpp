// Indented as the oracle Emacs's c++-ts-mode indents it, in its GNU
// style: there is no formatter in the author's setup for C++.

#include <map>
#include <string>
#include <vector>

#define SQUARE(x) ((x) * (x))
#define EACH(i, n) for (int i = 0; i < (n); ++i)

#ifdef SHAPES_TRACE
#  include <cstdio>
void trace (const char *what);
#else
#define trace(what) ((void) 0)
#endif

/* Shapes, and what can be measured about them.
   Areas are in square units.

   An example line, further in,
   and the one after it.  */
namespace shapes
  {

    /**
     * What a shape is.
     */
    enum class Kind
    {
      Circle,
      Square = 4,
    };

    struct Point
    {
      double x = 0;
      double y = 0;

      Point operator+ (const Point &other) const
      {
        return {x + other.x,
                y + other.y};
      }
    };

    union Value
    {
      long whole;
      double real;
    };

    class Shape
      {
      public:
        explicit Shape (std::string name, Kind kind = Kind::Circle)
        : name_ (std::move (name)),
          kind_ (kind)
        {
        }
      virtual ~Shape () = default;

      virtual double area () const = 0;
      const std::string &name () const { return name_; }

      protected:
        std::string name_;
        Kind kind_;

      private:
        static int count_;
#ifdef SHAPES_TRACE
        int traced_ = 0;
        int skipped_ = 0;
#endif
        };

    template <typename T>
    class Box : public Shape
      {
      public:
        Box (T width, T height)
        : Shape ("box", Kind::Square), width_ (width), height_ (height)
        {
        }

      double
      area () const override
      {
        return static_cast<double> (width_)
          * static_cast<double> (height_);
      }

      template <typename U>
      auto
      scaled (U factor) const -> Box<T>
      {
        return Box<T> (width_ * factor,
                       height_ * factor);
      }

      private:
        T width_;
        T height_;
      };

    namespace detail
      {
        const std::map<std::string, std::vector<int>> sizes = {
          {"small", {1, 2}},
          {"large", {10, 20,
                     30}},
        };

        const char *const banner = "shapes "
        "version "
        "two";

        const char *const usage = R"(usage:
          shapes [--trace] FILE...
          )";
      }

    static double
    total (const std::vector<const Shape *> &shapes, double scale,
           bool skip_empty)
    {
      double sum = 0;
      for (const Shape *shape : shapes)
        {
          if (shape == nullptr)
            continue;
          else if (skip_empty
            && shape->area () == 0)
            {
              trace ("empty");
              continue;
            }
          else
            sum += shape->area ();
        }
      for (std::size_t i = 0;
           i < shapes.size ();
           ++i)
        sum += 0;
      int tries = 3;
      while (tries > 0)
        tries--;
      do
        {
          sum *= scale;
        }
      while (sum < 1 && sum > 0);
      return sum > 100
        ? 100
        : sum;
    }

    int
    classify (const Shape &shape, int depth)
    {
      switch (depth)
        {
        case 0:
          return -1;
        case 1:
        case 2:
          {
            int doubled = depth * 2;
            return doubled;
          }
        default:
          break;
        }
      auto bigger = [&shape] (double than) {
        return shape.area () > than;
      };
      if (bigger (10))
        goto large;
      try
        {
          return shape.name ()
            .substr (0, 3)
            .size ();
        }
        catch (const std::exception &e)
          {
            trace (e.what ());
          }
#if defined(SHAPES_STRICT)
      if (depth > 8)
        return -2;
      depth--;
#endif
      EACH (i, depth) {
        trace ("step");
        depth--;
      }
      return 0;
 large:
      return 1;
    }

    extern "C"
      {
        int shapes_version (void);
      }

  }  // namespace shapes

int
main (int argc,
      char **argv)
{
  shapes::Box<int> box (2, 3);
  std::vector<const shapes::Shape *> all = {
    &box,
  };
  return shapes::classify (box,
                           argc + static_cast<int> (shapes::total (all, 1.5,
                                                                   false)));
}
