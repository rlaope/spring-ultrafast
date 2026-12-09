import java.util.ArrayList;
import java.util.Collection;
import java.util.Comparator;
import java.util.List;
import java.util.stream.Stream;

public class SortStreamProbe {
    static int comparisons;
    static int trace;
    static final RuntimeException failure = new RuntimeException();

    static class Item {
        final int key;
        final int number;
        Item(int key, int number) { this.key = key; this.number = number; }
        public String toString() { return key + ":" + number; }
    }

    static int compare(Item left, Item right) {
        comparisons++;
        trace = trace * 31 + left.number;
        trace = trace * 31 + right.number;
        return left.key - right.key;
    }

    static void check(int length, int pattern) {
        Collection<Item> source = new ArrayList<>();
        int random = length * 18 + 1;
        for (int i = 0; i < length; i++) {
            random = random * 1664525 + 1013904223;
            int key;
            if (pattern == 0) key = (random >>> 24) & 63;
            else if (pattern == 1) key = (i % 41) + ((length - i) / 41) * 50;
            else key = (length - i) / 3;
            source.add(new Item(key, i));
        }
        comparisons = 0;
        trace = 0;
        Comparator<Item> comparator = SortStreamProbe::compare;
        Stream<Item> sorted = source.stream().sorted(comparator);
        System.out.println(comparisons == 0);
        List<Item> list = sorted.toList();
        int digest = 0;
        for (Item i : list) digest = (digest * 31 + i.key) * 31 + i.number;
        System.out.println(length + ":" + pattern + ":" + comparisons + ":" + trace + ":" + digest);
    }

    public static void main(String[] args) {
        int[] lengths = {0, 1, 14, 31, 32, 33, 64, 101, 122, 137, 513, 2293};
        for (int n : lengths) for (int pattern = 0; pattern < 3; pattern++) check(n, pattern);
        Collection<Item> source = new ArrayList<>();
        source.add(new Item(2, 0));
        source.add(new Item(3, 1));
        Stream<Item> head = source.stream();
        try { head.sorted(null); } catch (NullPointerException e) { System.out.println("null comparator"); }
        try { System.out.println(head.findFirst().get()); }
        catch (IllegalStateException e) { System.out.println("null comparator linked upstream"); }
        head = source.stream().sorted(SortStreamProbe::compare);
        source.add(new Item(0, 2));
        System.out.println(head.findFirst().get());
        try { source.stream().sorted((a, b) -> { throw failure; }).toList(); }
        catch (RuntimeException e) { System.out.println(e == failure); }
        System.out.println(source.stream().sorted(SortStreamProbe::compare).map(i -> i.toString()).findFirst().get());
    }
}
