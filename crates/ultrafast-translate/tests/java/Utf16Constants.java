public class Utf16Constants {
    static final String HIGH = "\ud800";
    static final String MIXED = "a" + HIGH + "\ud83d\ude00" + "\udc00z";

    public static void main(String[] args) {
        String lone = "\ud800";
        System.out.println(lone == HIGH);
        System.out.println(lone.length());
        System.out.println((int) lone.charAt(0));
        System.out.println(MIXED.length());
        for (int i = 0; i < MIXED.length(); i++) {
            System.out.println((int) MIXED.charAt(i));
        }
        System.out.println(lone);
    }
}
