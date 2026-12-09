import java.util.Comparator;
import java.util.function.Function;

public class ComparatorProbe {
    static String events = "";
    static final RuntimeException failure = new RuntimeException();

    static class Key implements Comparable<Key> {
        final int number;
        Key(int number) { this.number = number; }
        public int compareTo(Key other) {
            events += "compare;";
            if (other == null) throw failure;
            return number - other.number;
        }
    }

    static class Row {
        final String id;
        final Key key;
        Row(String id, Key key) { this.id = id; this.key = key; }
        Key key() {
            events += id + ";";
            return key;
        }
    }

    public static void main(String[] args) {
        Row a = new Row("a", new Key(10));
        Row b = new Row("b", new Key(3));
        Row c = new Row("c", null);
        Comparator<Row> natural = Comparator.comparing(Row::key);
        System.out.println(natural.compare(a, b));
        System.out.println(events);
        events = "";
        Function<Row, Key> extract = Row::key;
        Comparator<Key> reverse = (left, right) -> right.compareTo(left);
        Comparator<Row> reversed = Comparator.comparing(extract, reverse);
        System.out.println(reversed.compare(a, b));
        System.out.println(events);
        events = "";
        try { natural.compare(c, a); } catch (NullPointerException e) { System.out.println(events); }
        try { natural.compare(a, c); } catch (RuntimeException e) { System.out.println(e == failure); }
        try { Comparator.comparing((Function<Row, Key>) null); } catch (NullPointerException e) { System.out.println("null extractor"); }
        try { Comparator.comparing(extract, null); } catch (NullPointerException e) { System.out.println("null comparator"); }
        Comparator<Key> handlesNull = (left, right) -> left == null ? -9 : 9;
        System.out.println(Comparator.comparing(extract, handlesNull).compare(c, a));
        System.out.println(reverse.compare(a.key, b.key));
    }
}
