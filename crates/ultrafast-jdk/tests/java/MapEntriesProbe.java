import java.util.ConcurrentModificationException;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.NoSuchElementException;
import java.util.Set;
import java.util.TreeMap;

public class MapEntriesProbe {
    static final class Key implements Comparable<Key> {
        final int value;
        Key(int value) { this.value = value; }
        public int hashCode() {
            System.out.println("hash " + value);
            return value;
        }
        public boolean equals(Object other) {
            System.out.println("equals " + value);
            return other instanceof Key && ((Key) other).value == value;
        }
        public int compareTo(Key other) {
            System.out.println("compare " + value + ":" + other.value);
            return value < other.value ? -1 : value > other.value ? 1 : 0;
        }
    }

    static void exercise(Map<Key, String> map) {
        Key c = new Key(3), a = new Key(1), b = new Key(2);
        Set<Map.Entry<Key, String>> view = map.entrySet();
        System.out.println(view == map.entrySet());
        map.put(c, "c");
        map.put(a, "a");
        map.put(b, "b");
        System.out.println("walk (no key callbacks)");
        System.out.println(view.size());
        Iterator<Map.Entry<Key, String>> iter = view.iterator();
        Map.Entry<Key, String> first = iter.next();
        System.out.println(view.iterator().next() == first);
        System.out.println(first.getKey().value + ":" + first.getValue());
        System.out.println(first.setValue("replaced"));
        while (iter.hasNext()) {
            Map.Entry<Key, String> entry = iter.next();
            System.out.println(entry.getKey().value + ":" + entry.getValue());
        }
        try {
            iter.next();
        } catch (NoSuchElementException ex) {
            System.out.println("exhausted");
        }
        System.out.println("lookup (calls the key protocol)");
        System.out.println(view.contains(first));
        System.out.println(view.contains("not an entry"));
        System.out.println(map.get(first.getKey()));
        map.put(first.getKey(), "overwritten");
        System.out.println(first.getValue());
        Iterator<Map.Entry<Key, String>> stale = view.iterator();
        map.remove(first.getKey());
        System.out.println(view.size());
        try {
            stale.next();
        } catch (ConcurrentModificationException ex) {
            System.out.println("modified");
        }
        try {
            iter.next();
        } catch (ConcurrentModificationException ex) {
            System.out.println("modified after exhaustion");
        } catch (NoSuchElementException ex) {
            System.out.println("still exhausted");
        }
        Map.Entry<Key, String> toRemove = view.iterator().next();
        System.out.println(view.remove(toRemove));
        System.out.println(view.size());
    }

    static void churnSorted() {
        Map<Integer, Integer> tree = new TreeMap<>();
        int seed = 241;
        for (int i = 0; i < 150; i++) {
            seed = seed * 1664525 + 1013904223;
            int key = (seed >>> 22) % 31;
            if ((seed & 1) == 0) tree.put(key, i);
            else tree.remove(key);
            for (Map.Entry<Integer, Integer> entry : tree.entrySet()) {
                System.out.print(entry.getKey() + ":" + entry.getValue() + ",");
            }
            System.out.println();
        }
    }

    public static void main(String[] args) {
        HashMap<Key, String> hashed = new HashMap<>();
        LinkedHashMap<Key, String> linked = new LinkedHashMap<>();
        TreeMap<Key, String> sorted = new TreeMap<>();
        System.out.println(hashed.entrySet().size());
        exercise(hashed);
        System.out.println(linked.entrySet().size());
        exercise(linked);
        System.out.println(sorted.entrySet().size());
        exercise(sorted);
        churnSorted();
    }
}
