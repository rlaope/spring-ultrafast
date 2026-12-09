import lombok.AllArgsConstructor;
import lombok.Builder;
import lombok.Data;
import lombok.Getter;
import lombok.NoArgsConstructor;
import lombok.NonNull;
import lombok.RequiredArgsConstructor;
import lombok.Setter;
import lombok.Value;
import lombok.With;

public class LombokProbe {
    @Data @NoArgsConstructor @AllArgsConstructor
    static class Counter {
        private int count;
        private boolean enabled;
    }

    @Value @Builder @With
    static class Reading {
        int count;
        @Builder.Default boolean enabled = true;
    }

    @RequiredArgsConstructor
    static class Named {
        @Getter @NonNull private final String name;
        @Getter @Setter private int count;
    }

    public static void main(String[] args) {
        Counter original = new Counter(5, true);
        Counter copy = new Counter();
        System.out.println(copy.setCount(5).setEnabled(true) == copy);
        System.out.println(original.getCount() + ":" + original.isEnabled());
        System.out.println(original.equals(copy));
        System.out.println(original.hashCode() == copy.hashCode());
        System.out.println(copy);
        copy.setCount(6);
        System.out.println(original.equals(copy));
        Reading a = Reading.builder().count(7).build();
        Reading b = a.withCount(8);
        System.out.println(a.getCount() + ":" + a.isEnabled() + ":" + b.getCount());
        System.out.println(a == a.withCount(7));
        System.out.println(Reading.builder().enabled(false).build());
        Named named = new Named("Ada");
        named.setCount(9);
        System.out.println(named.getName() + ":" + named.getCount());
        try {
            new Named(null);
        } catch (NullPointerException e) {
            System.out.println(((Throwable) e).getMessage());
        }
    }
}
