import java.util.ArrayList;
import java.util.Collection;
import java.util.ConcurrentModificationException;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

public class HashOrderProbe {
    static final RuntimeException failure = new RuntimeException();

    static class Key implements Comparable<Key> {
        final int id;
        final int hash;
        Key(int id, int hash) { this.id = id; this.hash = hash; }
        public int hashCode() { return hash; }
        public boolean equals(Object other) { return other instanceof Key && id == ((Key) other).id; }
        public int compareTo(Key other) { return id - other.id; }
        public String toString() { return "K" + id; }
    }

    static class ThrowingKey {
        public int hashCode() { throw failure; }
    }

    static void show(Set<?> values) {
        for (Object value : values) System.out.print(value + ";");
        System.out.println();
    }

    static void churn() {
        Map<Key, Integer> map = new HashMap<>();
        int random = 123456789;
        for (int step = 0; step < 768; step++) {
            random = random * 1664525 + 1013904223;
            int id = (random >>> 16) & 63;
            Key key = new Key(id, (id & 3) * 128 + 0x30003);
            if ((random & 3) == 0) map.remove(key);
            else map.put(key, step);
            if (step % 37 == 0) {
                show(map.keySet());
                Object erased = map;
                System.out.println(erased.hashCode());
            }
        }
        System.out.println(String.valueOf((Object) map));
        Map<Key, Integer> same = new HashMap<>();
        for (Key key : map.keySet()) same.put(key, map.get(key));
        Object erased = map;
        System.out.println(erased.equals(same));
    }

    public static void main(String[] args) {
        Map<Key, String> map = new HashMap<>();
        Set<Key> values = new HashSet<>();
        Set<Key> ordered = new LinkedHashSet<>();
        Set<Key> view = map.keySet();
        int[] order = {7, 2, 5, 12, 6, 9, 1, 4, 16, 11, 3, 15, 14, 13, 10, 8, 17, 18, 0};
        for (int n : order) {
            // Two equal-spread-hash groups share a bucket at capacity 64, then
            // diverge when enough unrelated keys grow the table to 128.
            Key key = new Key(n, n < 14 ? 0x20002 : 0x20042);
            values.add(key); ordered.add(key); map.put(key, "value=" + n);
        }
        show(values); show(ordered); show(view);
        System.out.println(map.put(new Key(7, 0x20002), "new"));
        System.out.println(map.get(new Key(7, 0x20002)));
        System.out.println(values.add(new Key(7, 0x20002)));
        System.out.println(values.contains(new Key(5, 0x20002)));
        for (int n = 20; n < 60; n++) {
            Key key = new Key(n, n);
            values.add(key); map.put(key, "unrelated");
        }
        show(values); show(view);
        for (int n = 0; n < 10; ++n) {
            System.out.println(values.remove(new Key(n, 0x20002)));
            System.out.println(map.remove(new Key(n, 0x20002)));
        }
        show(values); show(view);
        System.out.println(values.add(null));
        System.out.println(values.contains(null));
        System.out.println(values.remove(null));
        System.out.println(map.put(null, "null key"));
        System.out.println(map.get(null));
        System.out.println(map.size());
        System.out.println(values.size());
        ordered.remove(new Key(7, 0x20002));
        ordered.add(new Key(7, 0x20002));
        show(ordered);
        Iterator<Key> iterator = values.iterator();
        iterator.next();
        values.add(new Key(99, 66));
        try { iterator.next(); } catch (ConcurrentModificationException e) { System.out.println("modified"); }
        Set<Object> throwing = new HashSet<>();
        try { throwing.add(new ThrowingKey()); } catch (RuntimeException e) { System.out.println(e == failure); }
        List<Integer> small = new ArrayList<>();
        Collection<Integer> source = small;
        for (int n = 0; n < 12; n++) source.add(31 - n * 2);
        Set<Integer> copy = new HashSet<>(source);
        show(copy);
        Object erased = copy;
        System.out.println(erased.equals(new HashSet<>(source)));
        System.out.println(erased.hashCode());
        churn();
    }
}
