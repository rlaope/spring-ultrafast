import java.util.Objects;

public class ObjectsProbe {
    static class Key {
        final int n;
        Key(int n) { this.n = n; }
        public boolean equals(Object other) {
            if (other == null) throw failure;
            return other instanceof Key && n == ((Key) other).n;
        }
        public int hashCode() { return n; }
        public String toString() { return n == 0 ? null : "key=" + n; }
    }

    static final RuntimeException failure = new RuntimeException();

    public static void main(String[] args) {
        Key a = new Key(2147483647);
        Key b = new Key(2147483647);
        Key c = new Key(0);
        System.out.println(Objects.equals(a, a));
        System.out.println(Objects.equals(a, b));
        System.out.println(Objects.equals(a, c));
        System.out.println(Objects.equals(null, a));
        System.out.println(Objects.equals(null, null));
        try { Objects.equals(a, null); } catch (RuntimeException e) { System.out.println(e == failure); }
        System.out.println(Objects.hash(a, null, c, "😀"));
        System.out.println(Objects.hash());
        System.out.println(Objects.hash((Object[]) null));
        System.out.println(Objects.hashCode(a));
        System.out.println(Objects.hashCode(null));
        System.out.println(Objects.toString(a));
        System.out.println(Objects.toString(null) == "null");
        System.out.println(Objects.toString(null, "fallback"));
        System.out.println(Objects.toString(c, "fallback") == null);
        System.out.println(Objects.requireNonNull(a) == a);
        try { Objects.requireNonNull(null); } catch (NullPointerException e) { System.out.println("null required"); }
        System.out.println(String.valueOf((Object) a));
        System.out.println(String.valueOf((Object) null) == "null");
        System.out.println(String.valueOf((Object) c) == null);
    }
}
