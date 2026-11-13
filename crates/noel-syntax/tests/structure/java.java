package demo;

import java.util.List;

/* Points (and lines). */
@SuppressWarnings({"unchecked", "rawtypes"})
class Point<T extends Number> {
    private final int[] xs = {1, 2};
    char c = '(';

    Point(int x) {
        this.xs[0] = x;  // ]
    }

    int sum(List<Integer> ys) {
        return ys.stream().map(y -> (y + 1)).reduce(0, Integer::sum);
    }

    String kind(int n) {
        return switch (n) {
            case 0 -> "{zero";
            default -> """
                many)""";
        };
    }
}

record Pair(int a, int b) {}
