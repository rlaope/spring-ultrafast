public class PatternSwitches {
    static int checks;
    static boolean nonempty(String value) { checks++; return value.length() != 0; }
    static String group(Object value) {
        return switch (value) {
            case null -> "null";
            case String s when nonempty(s) -> "text:" + s;
            case String s -> "empty:" + s;
            case Integer n -> { yield "number:" + n; }
            default -> "other";
        };
    }
    public static void main(String[] args) {
        System.out.println(group(null));
        System.out.println(group("hello"));
        System.out.println(group(""));
        System.out.println(group(12));
        System.out.println(group(new Object()));
        System.out.println(checks);
    }
}
