import java.util.List;
import java.util.Optional;
import java.util.function.BiFunction;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.PageImpl;
import org.springframework.data.domain.PageRequest;
import org.springframework.data.domain.Pageable;
import org.springframework.data.util.Optionals;

public class SpringDataHostProbe {
    static int calls;

    static String combine(String a, String b) {
        calls++;
        return a + b;
    }

    static void show(Page<String> page) {
        System.out.println(page.getTotalPages() + "/" + page.getTotalElements() + ":" + page.isEmpty());
        var content = page.getContent();
        System.out.println(content);
        System.out.println(page.stream().toList());
        try {
            content.add("forbidden");
        } catch (UnsupportedOperationException failure) {
            System.out.println("read-only");
        }
    }

    public static void main(String[] args) {
        Pageable requested = PageRequest.of(2, 4);
        System.out.println(requested.getPageNumber() + "/" + requested.getPageSize() + "/" + requested.getOffset());
        Pageable wide = PageRequest.of(2147483647, 2147483647);
        System.out.println(wide.getOffset());
        for (int[] pair : new int[][]{{-1, 0}, {0, 0}}) {
            try {
                PageRequest.of(pair[0], pair[1]);
            } catch (IllegalArgumentException failure) {
                System.out.println(failure.getMessage());
            }
        }
        Page<String> empty = Page.empty();
        show(empty);
        Page<String> page = new PageImpl<>(List.of("a", "b"), requested, 3);
        show(page);
        Object requestObject = requested;
        Object pageObject = page;
        Object emptyObject = empty;
        System.out.println(requestObject);
        System.out.println(requestObject.equals(PageRequest.of(2, 4)) + "/" + requestObject.hashCode());
        System.out.println(emptyObject);
        System.out.println(emptyObject.equals(Page.empty()) + "/" + emptyObject.hashCode());
        System.out.println(pageObject);
        System.out.println(pageObject.equals(new PageImpl<>(List.of("a", "b"), PageRequest.of(2, 4), 10)) + "/" + pageObject.hashCode());
        show(page.map(item -> item + "!"));
        show(page.map(item -> null));
        try {
            page.map(null);
        } catch (IllegalArgumentException failure) {
            System.out.println(failure.getMessage());
        }
        RuntimeException sentinel = new RuntimeException("sentinel");
        try {
            page.map(item -> { throw sentinel; });
        } catch (RuntimeException failure) {
            System.out.println(failure == sentinel);
        }
        BiFunction<String, String, String> callback = SpringDataHostProbe::combine;
        var one = Optional.of("a");
        var two = Optional.of("b");
        Optional<String> missing = Optional.empty();
        System.out.println(Optionals.mapIfAllPresent(one, two, callback).get());
        System.out.println(Optionals.mapIfAllPresent(one, missing, callback).isEmpty());
        System.out.println(Optionals.mapIfAllPresent(missing, two, callback).isEmpty());
        System.out.println(Optionals.mapIfAllPresent(one, two, (a, b) -> null).isEmpty());
        System.out.println("calls=" + calls);
        try {
            Optionals.mapIfAllPresent(missing, null, callback);
        } catch (IllegalArgumentException failure) {
            System.out.println(failure.getMessage());
        }
        try {
            Optionals.mapIfAllPresent(missing, two, null);
        } catch (IllegalArgumentException failure) {
            System.out.println(failure.getMessage());
        }
    }
}
