public class Switches {
    static int calls;
    static String evaluate(String s) { calls++; return s; }

    static int statement(String s) {
        int value = 0;
        switch (evaluate(s)) {
            case "FB": value = 1;
            case "Ea": value += 2; break;
            default: value = 3;
            case "yes": value += 4;
        }
        return value;
    }

    static int expression(int n) {
        return switch (n) {
            case 1, 2 -> 3;
            case 4 -> { if (calls == 4) yield 5; yield 6; }
            default -> 7;
        };
    }

    public static void main(String[] args) {
        System.out.println(statement("FB"));
        System.out.println(statement("Ea"));
        System.out.println(statement("yes"));
        System.out.println(statement("other"));
        System.out.println(expression(4));
        System.out.println(expression(2));
        System.out.println(expression(3));
        try { statement(null); }
        catch (NullPointerException expected) { System.out.println(calls); }
    }
}
