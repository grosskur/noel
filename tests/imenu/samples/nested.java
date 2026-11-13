package demo;

public class Outer {
    interface Visitor<T> {
        T visit(Node n);

        default void done() {}
    }

    static class Node {
        record Edge(Node to, int weight) {
            int doubled() {
                return weight * 2;
            }
        }

        enum Color {
            RED,
            BLACK;

            Color flip() {
                return this == RED ? BLACK : RED;
            }
        }

        void accept(Visitor<?> v) {
            v.visit(this);
        }

        class Inner {
            void touch() {}
        }
    }

    Runnable runner() {
        return new Runnable() {
            public void run() {}
        };
    }

    <T extends Comparable<T>> T max(T a, T b) {
        return a.compareTo(b) > 0 ? a : b;
    }
}

interface Shape {
    double area();
}

record Point(int x, int y) {
    static Point origin() {
        return new Point(0, 0);
    }
}

@interface Marker {}
