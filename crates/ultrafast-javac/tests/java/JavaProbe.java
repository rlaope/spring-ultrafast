import java.util.List;

class JavaProbe {
    static final String FOLD = "UF" + (2147483647 + 1);
    static String choose(long value) { return "widen"; }
    static String choose(Integer value) { return "box"; }
    static String choose(String... values) { return "varargs"; }
    static <T> T head(List<T> values) { return values.get(0); }
    static <T> T target() { return null; }
    static <T> T apply(java.util.function.Supplier<T> action) { return action.get(); }

    static void probe() {
        var a = choose(1);
        var b = choose(Integer.valueOf(2));
        var c = choose("one", "two");
        var d = head(List.of("first"));
        String e = target();
        String f = apply(() -> "lambda");
        java.util.function.LongFunction<String> g = JavaProbe::choose;
        var h = g.apply(2);
    }
}
