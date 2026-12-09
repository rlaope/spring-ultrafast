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

    public static void main(String[] args) {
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
        counter = null;
        try { counter.addAndGet(argument()); }
        catch (NullPointerException expected) { System.out.println(order); }
    }
}
