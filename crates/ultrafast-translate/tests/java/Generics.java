public class Generics {
    interface Mapper<A, B> { B apply(A input); }
    static class Text implements Mapper<String, String> {
        public String apply(String input) { return input + "!"; }
    }
    static class Holder<T> {
        T item;
        Holder(T item) { this.item = item; }
        T get() { return item; }
    }
    static <T> T identity(T value) { return value; }
    static String render(String value) { return value + "?"; }
    static String spread(String... values) {
        String result = "";
        for (String value : values) result += value;
        return result;
    }

    public static void main(String[] args) {
        System.out.println(spread("a", "b"));
        System.out.println(spread(new String[] {"fixed"}));
        System.out.println(spread().length());
        Holder<String> holder = new Holder<>(identity("text"));
        System.out.println(holder.get().length());
        Mapper<String, String> direct = new Text();
        System.out.println(direct.apply(holder.item));
        Mapper<String, Integer> lambda = value -> value.length();
        System.out.println(lambda.apply("map"));
        Mapper<String, String> ref = Generics::render;
        System.out.println(ref.apply("method"));
        Mapper<String, String> genericRef = Generics::identity;
        System.out.println(genericRef.apply("inferred"));
        Mapper raw = direct;
        try { raw.apply(99); }
        catch (ClassCastException expected) { System.out.println("bridge cast"); }
        Mapper lambdaRaw = lambda;
        try { lambdaRaw.apply(99); }
        catch (ClassCastException expected) { System.out.println("lambda cast"); }
        Holder mixed = holder;
        mixed.item = 42;
        try { System.out.println(holder.item.length()); }
        catch (ClassCastException expected) { System.out.println("field cast"); }
        try { System.out.println(holder.get().length()); }
        catch (ClassCastException expected) { System.out.println("return cast"); }
    }
}
