public class Records {
    record Pair(int count, String label) {
        Pair { count += 2; if (label == null) label = "empty"; }
    }

    record Canonical(int x, boolean active) {
        Canonical(int x, boolean active) { this.x = x * 2; this.active = active; }
        Canonical(int x) { this(x, true); }
    }

    record Plain(long value) {}

    public static void main(String[] args) {
        Pair a = new Pair(4, null);
        Pair b = new Pair(4, "empty");
        System.out.println(a.count());
        System.out.println(a.label());
        System.out.println(a.equals(b));
        System.out.println(a == b);
        System.out.println(a.hashCode());
        System.out.println(a);
        Object c = new Canonical(3);
        System.out.println(c);
        System.out.println(c.equals(a));
        System.out.println(c.hashCode());
        System.out.println(new Plain(4294967298L));
        System.out.println(new Plain(4294967298L).hashCode());
    }
}
