import java.util.Locale;

public class LocaleProbe {
    public static void main(String[] args) {
        Locale english = Locale.ENGLISH;
        Object throughObject = english;
        System.out.println(english == Locale.ENGLISH);
        System.out.println(english.equals(Locale.ENGLISH));
        System.out.println(throughObject.equals(Locale.ENGLISH));
        System.out.println(english.equals("en"));
        System.out.println(english.equals(null));
        System.out.println(english.hashCode());
        System.out.println(throughObject.hashCode());
        System.out.println(english.toString());
        System.out.println(throughObject.toString());
    }
}
