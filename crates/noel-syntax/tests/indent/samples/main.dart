// Two spaces, as in dart format (tall style).
import 'dart:math';

abstract class Shape {
  double area();
}

class Point extends Object
    implements Shape {
  final double x;
  final double y;

  const Point(
    this.x,
    this.y, {
    bool origin = false,
  }) : assert(origin || x >= 0),
       assert(origin || y >= 0);

  @override
  double area() =>
      sqrt(x * x + y * y);

  String describe(int kind) {
    switch (kind) {
      case 0:
        return 'zero';
      // Non-zero points.
      default:
        return '($x, $y)';
    }
  }
}

void main() {
  final points = [
    Point(1, 2),
    Point(3, 4),
  ];
  final names = points
      .where((p) => p.x > 0)
      .map((p) => p.describe(1))
      .toList();
  final buffer = StringBuffer()
    ..writeAll(names, ', ')
    ..writeln();
  for (final p in points) {
    print('distance: ${p.area()} $buffer');
  }
}
