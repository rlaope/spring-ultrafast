import java.util.Collections;
import java.util.Iterator;
import java.util.NoSuchElementException;
import java.util.Set;

public class SingletonProbe {
    static class Key {
        final int number;
        Key(int number) { this.number = number; }
        public boolean equals(Object other) { return other instanceof Key && number == ((Key) other).number; }
        public int hashCode() { return number; }
        public String toString() { return "key:" + number; }
    }

    public static void main(String[] args) {
        Key key = new Key(3);
        Set<Key> set = Collections.singleton(key);
        System.out.println(set.contains(new Key(3)));
        System.out.println(set.size());
        System.out.println(!set.remove(new Key(9)));
        try { set.remove(new Key(3)); } catch (UnsupportedOperationException e) { System.out.println(e.getMessage() == null); }
        try { set.add(key); } catch (UnsupportedOperationException e) { System.out.println("immutable add"); }
        Iterator<Key> it = set.iterator();
        System.out.println(it.hasNext() && it.next() == key && !it.hasNext());
        try { it.next(); } catch (NoSuchElementException e) { System.out.println("exhausted"); }
        Object erased = set;
        System.out.println(erased.equals(Collections.singleton(new Key(3))));
        System.out.println(erased.hashCode());
        System.out.println(erased);
        Set<Key> nullable = Collections.singleton(null);
        System.out.println(nullable.contains(null));
        for (Key value : nullable) System.out.println(value == null);
    }
}
