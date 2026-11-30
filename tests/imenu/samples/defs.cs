// What csharp-ts-mode's index lists: classes, interfaces, enums, records,
// structs and methods, nested as they are.
namespace Demo
{
    public interface IShape
    {
        double Area();
        string Name { get; }
    }

    public enum Kind { Round, Square }

    public record Point(int X, int Y)
    {
        public Point Scale(int by) => new(X * by, Y * by);
    }

    public record struct Size(int W, int H);

    public struct Box
    {
        public int Width;
        public int Volume() { return Width * Width * Width; }
    }

    public abstract class Shape : IShape
    {
        public abstract double Area();
        public string Name => "shape";
        protected Shape() { }
        public static Shape operator +(Shape a, Shape b) => a;

        public class Circle : Shape
        {
            public override double Area() { return 3.14; }
            double IShape.Area() => Area();

            private enum Mode { Fast, Exact }

            public T Convert<T>(T value) where T : struct
            {
                int Twice(int n) { return n * 2; }
                return value;
            }
        }
    }
}

class Outside
{
    void Run() { }
}
