/*
 * Inventory: stock levels per warehouse, with reservations that expire.
 */
package com.example.inventory;

import static java.util.Objects.requireNonNull;

import java.time.Duration;
import java.time.Instant;
import java.util.*;
import java.util.function.Function;
import java.util.stream.Collectors;

/** Where a reservation came from. */
enum Source {
    WEB("web"),
    STORE("store"),
    PHONE("phone") {
        @Override
        String label() {
            return "phone order";
        }
    };

    private final String name;

    Source(String name) {
        this.name = name;
    }

    String label() {
        return name;
    }
}

@Retention(RetentionPolicy.RUNTIME)
@interface Audited {
    String value() default "";

    int level() default 1;
}

sealed interface Event permits Reserved, Released {}

record Reserved(String sku, int quantity, Instant at) implements Event {
    Reserved {
        if (quantity <= 0) {
            throw new IllegalArgumentException("quantity must be positive: " + quantity);
        }
    }
}

record Released(String sku, int quantity) implements Event {}

@Audited(value = "inventory", level = 2)
public final class Inventory<K extends Comparable<K>> implements Iterable<K> {
    public static final int MAX_ITEMS = 10_000;
    private static final Duration HOLD = Duration.ofMinutes(15);
    private static final long MASK = 0xFF_FFL;
    private static final int FLAGS = 0b1010;
    private static final int MODE = 0755;
    private static final double RATE = 1.5e-3;
    private static final float SCALE = 0x1.8p1f;

    private final Map<K, Integer> stock = new TreeMap<>();
    private final List<Event> log = new ArrayList<>();
    private volatile boolean closed = false;
    private char separator = ',';

    public Inventory() {
        this(Collections.emptyMap());
    }

    public Inventory(Map<K, Integer> initial) {
        super();
        requireNonNull(initial, "initial");
        stock.putAll(initial);
    }

    @Override
    public Iterator<K> iterator() {
        return stock.keySet().iterator();
    }

    /**
     * Reserves {@code quantity} of {@code sku}, if there is enough.
     *
     * @return whether the reservation was made
     */
    public synchronized boolean reserve(K sku, int quantity) throws InterruptedException {
        if (closed || quantity > MAX_ITEMS) {
            return false;
        }
        var have = stock.getOrDefault(sku, 0);
        if (have < quantity) {
            return false;
        }
        stock.put(sku, have - quantity);
        log.add(new Reserved(sku.toString(), quantity, Instant.now()));
        return true;
    }

    public void release(K sku, int quantity) {
        stock.merge(sku, quantity, Integer::sum);
        log.add(new Released(String.valueOf(sku), quantity));
    }

    static String describe(Event e) {
        return switch (e) {
            case Reserved r when r.quantity() > 100 -> "large reservation of " + r.sku();
            case Reserved r -> "reservation of " + r.sku();
            case Released(String sku, int n) -> {
                String what = n == 1 ? "one" : Integer.toString(n);
                yield "release of " + what + " " + sku;
            }
        };
    }

    int total() {
        int sum = 0;
        outer:
        for (K key : stock.keySet()) {
            for (int i = 0; i < 3; i++) {
                if (key == null) {
                    continue outer;
                }
            }
            sum += stock.get(key);
        }
        return sum;
    }

    Map<Boolean, List<K>> partition(int threshold) {
        Function<K, Boolean> low = k -> stock.get(k) < threshold;
        return stock.keySet().stream().collect(Collectors.partitioningBy(low::apply));
    }

    String report() {
        String header = """
            SKU\tQuantity
            ---\t--------
            """;
        StringBuilder sb = new StringBuilder(header);
        for (Map.Entry<K, Integer> entry : stock.entrySet()) {
            sb.append(entry.getKey()).append(separator).append(entry.getValue()).append('\n');
        }
        return sb.toString();
    }

    void close() {
        try (var out = new java.io.StringWriter()) {
            out.write(report());
        } catch (java.io.IOException | RuntimeException e) {
            System.err.println("close failed: " + e.getMessage());
        } finally {
            closed = true;
        }
        assert closed : "still open";
        Object o = stock;
        if (o instanceof Map<?, ?> m && !m.isEmpty()) {
            int[] counts = new int[] {1, 2, 3};
            System.out.println(counts.length + " " + this.getClass().getSimpleName());
        }
        do {
            separator = ';';
        } while (separator != ';');
        Object nothing = null;
    }
}
