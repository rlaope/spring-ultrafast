import java.util.Locale;

public class FullCaseProbe {
    static void compare(String source, Locale locale) {
        dump(source.toLowerCase(locale));
        dump(source.toUpperCase(locale));
    }

    static void dump(String text) {
        for (int i = 0; i < text.length(); i++) {
            System.out.print((int) text.charAt(i));
            System.out.print(',');
        }
        System.out.println();
    }

    public static void main(String[] args) {
        Locale initial = Locale.getDefault();
        String sample = "Iİiı J StraßE ﬃ ᾀ \uD801\uDC28 \uD800Σ \uA7CB";
        dump(sample.toLowerCase());
        dump(sample.toUpperCase());
        compare(sample, initial);
        compare(sample, Locale.ROOT);
        Locale tr = new Locale("TR", "tr");
        Locale az = new Locale("az");
        Locale lt = new Locale("lt", "LT");
        compare("I I\u0307 I\u0323\u0307 I\u0301\u0307 İ i ı", tr);
        compare("I I\u0307 I\u0323\u0307 I\u0301\u0307 İ i ı", az);
        compare("I\u0323\u0301 J\u0301 Į\u0300 ÌÍĨ i\u0307 j\u0323\u0307 i\u0301\u0307 ᵢ\u0307", lt);
        String boundaries = "Σ ΟΣ ΟΣΑ AΣ-Λ AΣ Λ AΣ.Λ AΣ3Λ AΣ_Λ AΣ:Λ ʰΣ AΣ\u0345 AΣ\u0301 AΣ\uFFFFΛ AΣ\uD801\uDC00 AΣ\uD800 ";
        compare(boundaries, Locale.ROOT);
        compare(boundaries + "AΣภาษาไทยA AΣกขคงΛ", new Locale("th", "TH"));
        compare(boundaries, new Locale("ja", "JP"));
        String[] fragments = {"A", "Σ", "ᾈ", "ᵢ", "\u0307", "\u0323", "\u0345", "-", ".", "0",
            "\uFFFF", "\uD801\uDC00", "\uD800", "\uDC00", "ไทย", "I", "\u0301", "İ", " "};
        int state = 211;
        for (int i = 0; i < 300; i++) {
            String input = "";
            for (int j = 0; j < 9; j++) {
                state = (state * 1664525 + 1013904223);
                input = input + fragments[(state >>> 1) % fragments.length];
            }
            compare(input, Locale.ROOT);
            compare(input, tr);
            compare(input, lt);
        }
        System.out.println(tr.toString());
        System.out.println(tr.hashCode());
        System.out.println(tr.equals(new Locale("tr", "TR")));
        Locale.setDefault(tr);
        dump(sample.toLowerCase());
        dump(sample.toUpperCase());
        System.out.println(Locale.getDefault() == tr);
        Locale.setDefault(lt);
        dump("I\u0301".toLowerCase());
        dump("i\u0307".toUpperCase());
        Locale.setDefault(initial);
        String lower = "already \uD800";
        String upper = "ALREADY \uDC00";
        System.out.println(lower == lower.toLowerCase(Locale.ROOT));
        System.out.println(upper == upper.toUpperCase(Locale.ROOT));
        try {
            lower.toLowerCase(null);
        } catch (NullPointerException error) {
            System.out.println("null lower locale:" + ((Throwable) error).getMessage());
        }
        try {
            upper.toUpperCase(null);
        } catch (NullPointerException error) {
            System.out.println("null upper locale:" + ((Throwable) error).getMessage());
        }
        try {
            Locale.setDefault(null);
        } catch (NullPointerException error) {
            System.out.println("null default locale:" + ((Throwable) error).getMessage());
        }
    }
}