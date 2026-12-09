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
        // Locale's hash algorithm changed across JDK releases; equality and
        // consistency (including erased dispatch) are the Java contract.
        int hash = english.hashCode();
        System.out.println(hash == Locale.ENGLISH.hashCode());
        System.out.println(hash == throughObject.hashCode());
        System.out.println(english.toString());
        System.out.println(throughObject.toString());
    }
}
