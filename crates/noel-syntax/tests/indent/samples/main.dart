// Two spaces, as in dart format.
import 'dart:math';

class Point {
  final double x;
  final double y;

  const Point(this.x, this.y);

  double distance() {
    return sqrt(x * x + y * y);
  }

  @override
  String toString() => '($x, $y)';
}

void main() {
  final points = [
    Point(1, 2),
    Point(3, 4),
  ];
  for (final p in points) {
    print('distance: ${p.distance()}');
  }
}
