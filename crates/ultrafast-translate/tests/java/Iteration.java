import java.util.Iterator;

public class Iteration {
    interface Numbers extends Iterable<Integer> {
        static int seed() { return 4; }
        default int delta() { return 1; }
    }
    static class Range implements Numbers {
        int started;
        public Iterator<Integer> iterator() {
            started++;
            return new Iterator<Integer>() {
                int n = Numbers.seed();
                public boolean hasNext() { return n <= 6; }
                public Integer next() { int item = n; n += delta(); return item; }
            };
        }
    }
    public static void main(String[] args) {
        Range values = new Range();
        int sum = 0;
        next: for (int n : values) {
            if (n == 4) continue next;
            sum += n;
            if (n == 5) break next;
        }
        for (Integer n : values) { int value = n; sum += value; }
        System.out.println(sum);
        System.out.println(values.started);
        try { for (int n : (Range)null) System.out.println(n); }
        catch (NullPointerException expected) { System.out.println("null iterable"); }
    }
}
