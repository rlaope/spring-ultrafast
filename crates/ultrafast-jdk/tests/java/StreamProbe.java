import java.util.ArrayList;
import java.util.Collection;
import java.util.ConcurrentModificationException;
import java.util.List;
import java.util.Optional;
import java.util.function.Function;
import java.util.stream.Collector;
import java.util.stream.Collectors;
import java.util.stream.Stream;

public class StreamProbe {
    static String events = "";
    static final RuntimeException failure = new RuntimeException();

    public static void main(String[] args) {
        Collection<String> words = new ArrayList<>();
        words.add("one");
        Stream<String> head = words.stream();
        Stream<String> pipeline = head.filter(s -> { events += "F" + s + ";"; return !s.equals("one"); })
            .map(s -> { events += "M" + s + ";"; return s.concat("!"); });
        System.out.println(events.isEmpty());
        words.add("two");
        words.add("three");
        Optional<String> first = pipeline.findFirst();
        System.out.println(first.orElse("missing"));
        System.out.println(events);
        try { head.findFirst(); } catch (IllegalStateException e) { System.out.println("linked"); }
        try { pipeline.toList(); } catch (IllegalStateException e) { System.out.println("consumed"); }
        List<String> result = words.stream().map(s -> s.equals("two") ? null : s).toList();
        System.out.println((Object) result);
        System.out.println(result.contains(null));
        try { result.add("four"); } catch (UnsupportedOperationException e) { System.out.println("immutable"); }
        Collector<String, ?, List<String>> collector = Collectors.toList();
        List<String> collected = words.stream().filter(s -> !s.equals("two")).collect(collector);
        collected.add("four");
        System.out.println((Object) collected);
        System.out.println(words.stream().filter(s -> false).findFirst().isEmpty());
        Stream<String> stable = words.stream();
        try { stable.filter(null); } catch (NullPointerException e) { System.out.println("null predicate"); }
        System.out.println(stable.findFirst().get());
        try { words.stream().map((Function<String, String>) null); } catch (NullPointerException e) { System.out.println("null mapper"); }
        try { words.stream().map(s -> (String) null).findFirst(); } catch (NullPointerException e) { System.out.println("null element"); }
        try { words.stream().map(s -> { throw failure; }).toList(); } catch (RuntimeException e) { System.out.println(e == failure); }
        events = "";
        Collection<String> mutable = new ArrayList<>();
        mutable.add("a");
        mutable.add("b");
        try {
            mutable.stream().map(s -> { events += s; mutable.add("x"); return s; }).toList();
        } catch (ConcurrentModificationException e) { System.out.println(events); }
        events = "";
        try {
            mutable.stream().map(s -> { events += s; mutable.add("x"); return s; }).findFirst();
        } catch (ConcurrentModificationException e) { System.out.println(events); }
    }
}
