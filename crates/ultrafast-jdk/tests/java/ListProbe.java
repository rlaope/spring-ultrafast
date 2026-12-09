import java.util.ArrayList;
import java.util.Collection;
import java.util.ConcurrentModificationException;
import java.util.Iterator;
import java.util.List;
import java.util.NoSuchElementException;

public class ListProbe {
    static class Item {
        final int n;
        Item(int n) { this.n = n; }
        public boolean equals(Object other) { return other instanceof Item && n == ((Item) other).n; }
        public int hashCode() { return n; }
        public String toString() { return "item:" + n; }
    }

    public static void main(String[] args) {
        ArrayList<Item> base = new ArrayList<>();
        List<Item> items = base;
        Collection<Item> collection = items;
        Item a = new Item(10);
        Item b = new Item(20);
        System.out.println(collection.add(a));
        System.out.println(items.add(null));
        System.out.println(items.contains(new Item(10)));
        System.out.println(items.contains(new Item(0)));
        System.out.println(items.contains(null));
        List<Item> fixed = List.of(a, b);
        System.out.println(items.addAll(fixed));
        System.out.println(items.size());
        System.out.println(items.get(0) == a);
        for (Item i : items) System.out.println(i);
        System.out.println((Object) items);
        Object erased = fixed;
        System.out.println(erased.equals(List.of(new Item(10), new Item(20))));
        System.out.println(erased.hashCode());
        System.out.println((Object) fixed);
        Item[] exact = new Item[4];
        System.out.println(items.toArray(exact) == exact);
        System.out.println(exact[1] == null);
        System.out.println(exact[3] == b);
        Item[] larger = new Item[] {b, b, b, b, b, b};
        System.out.println(items.toArray(larger) == larger);
        System.out.println(larger[4] == null && larger[5] == b);
        Item[] shorter = items.toArray(new Item[0]);
        System.out.println(shorter.length);
        System.out.println(shorter[0] == a);
        Object[] copy = items.toArray();
        copy[0] = b;
        System.out.println(items.get(0) == a);
        Iterator<Item> iterator = items.iterator();
        System.out.println(iterator.next() == a);
        items.add(b);
        try { iterator.next(); } catch (ConcurrentModificationException e) { System.out.println("modified"); }
        Iterator<Item> it = fixed.iterator();
        System.out.println(it.next() == a && it.next() == b && !it.hasNext());
        try { it.next(); } catch (NoSuchElementException e) { System.out.println("exhausted"); }
        try { fixed.add(a); } catch (UnsupportedOperationException e) { System.out.println("immutable"); }
        try { fixed.addAll(items); } catch (UnsupportedOperationException e) { System.out.println("immutable bulk"); }
        try { fixed.contains(null); } catch (NullPointerException e) { System.out.println("null query"); }
        try { List.of(a, null); } catch (NullPointerException e) { System.out.println("null element"); }
        try { items.toArray(new String[1]); } catch (ArrayStoreException e) { System.out.println("wrong component"); }
        try { items.get(-1); } catch (IndexOutOfBoundsException e) { System.out.println("negative index"); }
    }
}
