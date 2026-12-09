import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

public class PropertiesProbe {
    @Retention(RetentionPolicy.RUNTIME)
    @interface Label { String value(); int rank() default 2; }
    @Retention(RetentionPolicy.SOURCE)
    @interface SourceOnly {}
    @interface ClassOnly {}

    static class GetterFailure extends RuntimeException {}

    static class Item {
        @Label("stored") @ClassOnly @SourceOnly
        private String name;
        Item(String name) { this.name = name; }
        private int reads;
        public String getName() { return "getter:" + name + ":" + ++reads; }
        public String getBroken() { throw new GetterFailure(); }
        public boolean isAvailable() { return true; }
    }
    static class Shelf {
        private Item item;
        Shelf(Item item) { this.item = item; }
        public Item getItem() { return item; }
    }
    public static Shelf factory() { return new Shelf(new Item("actual")); }

    public static void main(String[] args) {
        Shelf shelf = factory();
        System.out.println("<p>" + shelf.getItem().getName() + "</p>");
        System.out.println(shelf.getItem().isAvailable());
        System.out.println(shelf.getItem().getName());
        try {
            shelf.getItem().getBroken();
            throw new AssertionError();
        } catch (GetterFailure expected) {}
    }
}
