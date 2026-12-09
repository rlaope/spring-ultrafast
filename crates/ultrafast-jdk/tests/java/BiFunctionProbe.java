import java.util.function.BiFunction;

public class BiFunctionProbe {
    static final RuntimeException failure = new RuntimeException();

    static String join(String left, Integer right) {
        if (right == null) throw failure;
        return left + ":" + right;
    }

    public static void main(String[] args) {
        BiFunction<String, Integer, String> source = BiFunctionProbe::join;
        System.out.println(source.apply("method ref", 27));
        System.out.println(source.apply(null, 9));
        BiFunction<String, Integer, String> lambda = (left, right) -> join(left, right);
        System.out.println(lambda.apply("lambda", 42));
        try { lambda.apply("null", null); }
        catch (RuntimeException e) { System.out.println(e == failure); }
    }
}
