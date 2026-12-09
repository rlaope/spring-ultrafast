import java.util.NoSuchElementException;
import java.util.Optional;
import java.util.function.Consumer;
import java.util.function.Function;
import java.util.function.Predicate;
import java.util.function.Supplier;

public class OptionalProbe {
    static int calls;
    static final RuntimeException failure = new RuntimeException();

    static String decorate(String value) {
        calls++;
        return value + "!";
    }

    static String fallback() {
        calls++;
        return "fallback";
    }

    public static void main(String[] args) {
        Function<String, String> mapper = OptionalProbe::decorate;
        Predicate<String> accept = x -> x.equals("yes");
        Consumer<String> print = x -> System.out.println("accept:" + x);
        Supplier<String> supply = OptionalProbe::fallback;
        Runnable otherwise = () -> System.out.println("empty");
        Optional<String> yes = Optional.of("yes");
        Optional<String> empty = Optional.ofNullable(null);
        System.out.println(empty == Optional.<String>empty());
        System.out.println(yes.isPresent() && !yes.isEmpty() && empty.isEmpty());
        System.out.println(yes.map(mapper).orElse("unused"));
        System.out.println(empty.map(mapper).orElseGet(supply));
        System.out.println(yes.orElseGet(null));
        System.out.println(yes.filter(accept) == yes);
        System.out.println(yes.filter(x -> false) == empty);
        System.out.println(empty.filter(accept) == empty);
        System.out.println(yes.map(x -> (String) null) == empty);
        Function<String, Optional<String>> promote = Optional::of;
        System.out.println(yes.flatMap(promote).get());
        yes.ifPresent(print);
        empty.ifPresent(null);
        yes.ifPresentOrElse(print, null);
        empty.ifPresentOrElse(null, otherwise);
        System.out.println(yes.orElseThrow(null));
        System.out.println(yes.orElseThrow());
        System.out.println(calls);
        Object erased = yes;
        System.out.println(erased.equals(Optional.of("yes")));
        System.out.println(erased.equals(empty));
        System.out.println(erased.hashCode());
        System.out.println(erased.toString());
        System.out.println(empty.toString());
        try { empty.map(null); } catch (NullPointerException e) { System.out.println("null mapper"); }
        try { empty.filter(null); } catch (NullPointerException e) { System.out.println("null predicate"); }
        try { Optional.of(null); } catch (NullPointerException e) { System.out.println("null item"); }
        Function<String, Optional<String>> discard = x -> null;
        try { yes.flatMap(discard); } catch (NullPointerException e) { System.out.println("null result"); }
        try { empty.get(); } catch (NoSuchElementException e) { System.out.println("empty get"); }
        try { empty.orElseThrow(); } catch (NoSuchElementException e) { System.out.println("empty throw"); }
        try { empty.orElseThrow(() -> failure); } catch (RuntimeException e) { System.out.println(e == failure); }
        try { yes.map(x -> { throw failure; }); } catch (RuntimeException e) { System.out.println(e == failure); }
    }
}
