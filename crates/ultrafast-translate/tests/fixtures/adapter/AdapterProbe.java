@Deprecated
public class AdapterProbe {
    static int order;

    static int argument() {
        order = order * 10 + 2;
        return -4;
    }

    static Math qualifier() {
        order = order * 10 + 1;
        return null;
    }

    static String format(String input) { return "mapped:" + input; }

    static final class K implements Comparable<K> {
        final int key;
        K(int key) { this.key = key; }
        public boolean equals(Object other) {
            return other instanceof K k && java.util.Objects.equals("k", "k") && key == k.key;
        }
        public int hashCode() { return key; }
        public String toString() { return "key=" + key; }
        public int compareTo(K other) { return key - other.key; }
    }

    static class HashOnly {
        public int hashCode() { return 25; }
    }

    static class Counter extends java.util.concurrent.atomic.AtomicInteger {
        Counter(int value) { super(value); }
    }

    enum Ordered { FIRST { public int marker() { return 1; } }, SECOND }

    static void callbacks() {
        System.out.println(java.util.Optional.ofNullable("a").map(s -> s + "!").orElse(""));
        System.out.println(java.util.Optional.ofNullable("b").map(AdapterProbe::format).orElse(""));
        System.out.println(java.util.Optional.<String>ofNullable(null).map(AdapterProbe::format).orElse("empty"));
        K first = new K(5);
        K second = new K(5);
        System.out.println(java.util.Objects.equals(first, second));
        System.out.println(java.util.Objects.hashCode(first));
        System.out.println(java.util.Objects.toString(first));
        System.out.println(java.util.Objects.toString(new HashOnly()));
        System.out.println(java.util.Objects.toString(new Counter(37)));
        System.out.println(java.util.Comparator.<K>naturalOrder().compare(first, new K(8)));
        System.out.println(java.util.Comparator.<String>naturalOrder().compare("a", "f"));
        System.out.println(java.util.Comparator.<Integer>naturalOrder().compare(100, 20));
        System.out.println(java.util.Comparator.<Ordered>naturalOrder().compare(Ordered.FIRST, Ordered.SECOND));
        java.util.Comparator raw = java.util.Comparator.<K>naturalOrder();
        try { raw.compare(first, "wrong type"); }
        catch (ClassCastException expected) { System.out.println("erased bridge cast"); }
        RuntimeException failure = new RuntimeException();
        try { java.util.Optional.ofNullable("x").map(s -> { throw failure; }); }
        catch (RuntimeException expected) { System.out.println(expected == failure); }
        try { java.util.Optional.ofNullable("x").map(s -> java.util.Objects.requireNonNull(null)); }
        catch (NullPointerException expected) { System.out.println("mapped failure"); }
    }

    static class A {}
    static class B extends A {}
    static void classObjects() {
        System.out.println(A.class.isAssignableFrom(new B().getClass()));
        System.out.println(B.class.isAssignableFrom(A.class));
        System.out.println(new B().getClass() == B.class);
        System.out.println(B.class.getName());
        System.out.println(B.class.getSimpleName());
        System.out.println(B[][].class.getName());
        System.out.println(B[][].class.getSimpleName());
        System.out.println(int[].class.getName());
        System.out.println(int.class.getSimpleName());
        System.out.println(Object[].class.isAssignableFrom(B[].class));
        System.out.println(Object[].class.isAssignableFrom(int[].class));
        try { A.class.isAssignableFrom(null); }
        catch (NullPointerException expected) { System.out.println("null class"); }
    }

    static void mappedStrings() {
        String bytes = new String(new byte[]{65, (byte)0xc3, (byte)0xa9, (byte)0xf0,
            (byte)0x9f, (byte)0x98, (byte)0x80, (byte)0xed, (byte)0xa0, (byte)0x80, 66});
        System.out.println(bytes);
        System.out.println(bytes.length());
        System.out.println(bytes.charAt(0));
        char[] data = {'a', (char)0xd800, 'b'};
        String chars = new String(data);
        data[0] = 'c';
        System.out.println(chars.charAt(0));
        System.out.println((int)chars.charAt(1));
        System.out.println(new String(new char[]{'a'}) == "a");
        System.out.println(new String(new byte[]{}).isEmpty());
        try { new String((byte[])null); }
        catch (NullPointerException expected) { System.out.println("null bytes"); }
    }

    static final class Detailed extends RuntimeException {
        public String getLocalizedMessage() { return "localized"; }
    }

    static void throwables() {
        RuntimeException cause = new RuntimeException("cause");
        Throwable wrapper = new IllegalArgumentException(cause);
        System.out.println(wrapper.getMessage());
        System.out.println(wrapper.getCause() == cause);
        System.out.println(wrapper.toString());
        System.out.println(new IllegalArgumentException(new Detailed()).getMessage());
        try { int[] values = {1}; System.out.println(values[4]); }
        catch (ArrayIndexOutOfBoundsException expected) { System.out.println(expected.getMessage()); }
        try { int zero = 0; System.out.println(1 / zero); }
        catch (ArithmeticException expected) { System.out.println(expected.toString()); }
        try { java.util.Objects.requireNonNull(null); }
        catch (NullPointerException expected) {
            System.out.println(expected.getMessage() == null);
            wrapper.addSuppressed(expected);
            System.out.println(wrapper.getSuppressed()[0] == expected);
        }
    }

    static void algorithmSubset() throws java.security.NoSuchAlgorithmException {
        final String algorithm = "Hmac" + "SHA256";
        System.out.println(javax.crypto.Mac.getInstance(algorithm).getAlgorithm());
        System.out.println(javax.crypto.Mac.getInstance("HmacSHA256").getAlgorithm());
    }

    public static void main(String[] args) throws java.security.NoSuchAlgorithmException {
        System.out.println(qualifier().abs(argument()));
        System.out.println(order);
        java.util.concurrent.atomic.AtomicInteger counter = new java.util.concurrent.atomic.AtomicInteger(3);
        System.out.println(counter.incrementAndGet());
        System.out.println(counter instanceof Number);
        Object object = counter;
        System.out.println(object.toString());
        System.out.println(Boolean.TRUE);
        java.util.List<String> list = java.util.Collections.singletonList("mapped iterable");
        for (String item : list) System.out.println(item);
        java.util.function.Function<String, String> reference = AdapterProbe::format;
        java.util.function.Function<String, String> lambda = text -> text + "!";
        System.out.println(reference.apply(lambda.apply("SAM")));
        callbacks();
        classObjects();
        mappedStrings();
        throwables();
        algorithmSubset();
        counter = null;
        try { counter.addAndGet(argument()); }
        catch (NullPointerException expected) { System.out.println(order); }
    }
}
