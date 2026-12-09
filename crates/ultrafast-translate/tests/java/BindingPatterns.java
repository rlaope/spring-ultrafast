public class BindingPatterns {
    static int calls;
    static Object next(Object x) { calls++; return x; }

    static int test(Object x) {
        if (!(next(x) instanceof String s)) return -1;
        if (next(x) instanceof String t && t.length() > 1) return s.length() + t.length();
        return s.length();
    }

    public static void main(String[] args) {
        System.out.println(test(null));
        System.out.println(test("a"));
        System.out.println(test("three"));
        System.out.println(calls);
        System.out.println(next("yes") instanceof String unused);
    }
}
