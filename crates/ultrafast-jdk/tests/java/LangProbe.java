public class LangProbe {
    public static void main(String[] args) {
        String text = "😀abc";
        System.out.println(Math.max(Integer.MIN_VALUE, -4));
        System.out.println(Math.max(4, -9));
        System.out.println(text.concat("😺"));
        System.out.println(text.concat("") == text);
        System.out.println("".concat(text) == text);
        System.out.println(text.startsWith("😀a"));
        System.out.println(text.startsWith("😀abcp"));
        System.out.println(text.startsWith(""));
        System.out.println(text.substring(0) == text);
        System.out.println(text.substring(2));
        System.out.println((int) text.substring(1).charAt(0));
        System.out.println(text.substring(5) == "");
        System.out.println("\t\u001c\u2003é \u3000".strip());
        System.out.println("\u00a0keep\u202f".strip().length());
        System.out.println(" \n ".strip() == "");
        System.out.println(text.strip() == text);
        try {
            text.substring(-1);
            System.out.println("unexpected success");
        } catch (StringIndexOutOfBoundsException expected) {
            System.out.println("negative index");
        }
        try {
            text.startsWith(null);
            System.out.println("unexpected success");
        } catch (NullPointerException expected) {
            System.out.println("null prefix");
        }
        try {
            text.concat(null);
            System.out.println("unexpected success");
        } catch (NullPointerException expected) {
            System.out.println("null suffix");
        }
    }
}
