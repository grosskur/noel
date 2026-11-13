// Indented as the oracle Emacs's java-ts-mode indents it: there is no
// formatter in the author's setup for Java.
package com.example.shapes;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.function.Function;

/**
 * Shapes, and what can be measured about them.
 *
 * <p>Areas are in square units.
 */
public final class Shapes {
    private static final double TAU = 2 * Math.PI;
    private static final String[] NAMES = {
        "circle",
        "square",
    };
    private final Map<String,
        List<Double>> sizes;

    @SuppressWarnings({
        "unchecked",
        "rawtypes",
    })
    public Shapes(Map<String, List<Double>> sizes) {
        this.sizes = sizes;
    }

    /** What a shape is. */
    enum Kind {
        CIRCLE("circle"),
        SQUARE("square") {
            @Override
                double area(double size) {
                return size * size;
            }
        };

        private final String label;

        Kind(String label) {
            this.label = label;
        }

        double area(double size) {
            return Math.PI * size * size;
        }
    }

    interface Measure {
        double of(double size);

        default String unit() {
            return "units";
        }
    }

    record Sized(String name, double size) {
        Sized {
            if (size < 0) {
                throw new IllegalArgumentException(
                    "negative size: " + size);
            }
        }
    }

    double total(Kind kind) {
        double sum = 0;
        for (double size : sizes.getOrDefault(kind.label, List.of())) {
            sum += kind.area(size);
        }
        return sum;
    }

    List<String> labels() {
        return sizes.keySet().stream()
                .filter(name -> !name.isEmpty())
                .map(String::toUpperCase)
                .sorted()
                .toList();
    }

    String describe(Object shape) {
        if (shape instanceof Sized s && s.size() > 10) {
            return "large " + s.name();
        } else if (shape instanceof Sized s) {
            return s.name();
        } else {
            return "unknown";
        }
    }

    int sides(Kind kind) {
        switch (kind) {
            case CIRCLE:
                return 0;
            case SQUARE:
                return 4;
            default:
                throw new IllegalStateException();
        }
    }

    String size(double area) {
        return switch ((int) area) {
            case 0 -> "none";
            case 1, 2, 3 -> "small";
            default -> {
                String what = area > 100
                    ? "huge"
                    : "medium";
                yield what;
            }
        };
    }

    double perimeter(double radius,
                     double scale) {
        double result = TAU
                        * radius
                        * scale;
        return result;
    }

    List<Double> grow(List<Double> in) {
        List<Double> out = new ArrayList<>();
        in.forEach(d -> {
            out.add(d * 2);
        });
        Function<Double, Double> half = d -> d / 2;
        outer:
            for (int i = 0; i < in.size(); i++) {
                int j = 0;
                do {
                    if (in.get(i) == null) {
                        continue outer;
                    }
                    j++;
                } while (j < 3);
                out.add(half.apply(in.get(i)));
            }
        return out;
    }

    String table() {
        String header = """
            name\tsize
            """;
        StringBuilder sb = new StringBuilder(header);
        try (var w = new java.io.StringWriter()) {
            w.write(header);
        } catch (java.io.IOException e) {
            throw new RuntimeException(e);
        } finally {
            sb.append("\n");
        }
        return sb.toString();
    }

    Runnable task() {
        return new Runnable() {
            @Override
            public void run() {
                System.out.println(NAMES[0]);
            }
        };
    }
}
