public class Enums {
    enum Flag { YES, NO }
    enum Counter {
        FIRST(7) { int amount() { return super.amount() + 5; } }, SECOND(4);
        static int init = FIRST.amount() + SECOND.amount();
        final int n;
        Counter(int n) { this.n = n; }
        int amount() { return n; }
    }

    static int branch(Counter value) {
        return switch (value) {
            case FIRST -> value.amount();
            case SECOND -> value.ordinal();
        };
    }

    public static void main(String[] args) {
        System.out.println(Flag.values()[1].ordinal());
        System.out.println(Flag.valueOf("YES"));
        Counter[] values = Counter.values();
        values[0] = null;
        System.out.println(Counter.values()[0]);
        System.out.println(Counter.valueOf("SECOND") == Counter.SECOND);
        System.out.println(branch(Counter.FIRST));
        System.out.println(branch(Counter.SECOND));
        System.out.println(Counter.init);
        System.out.println(Counter.FIRST.name());
        try { Counter.valueOf("not found"); }
        catch (IllegalArgumentException expected) { System.out.println("missing"); }
    }
}
