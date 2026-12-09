import org.apache.commons.lang3.ObjectUtils;
import org.apache.commons.lang3.StringUtils;

public class LangProbe {
    static class Sequence implements CharSequence {
        int seen;
        public int length() { return 4; }
        public char charAt(int index) {
            seen++;
            return index < 2 ? ' ' : 'A';
        }
        public CharSequence subSequence(int start, int end) { return null; }
    }

    public static void main(String[] args) {
        String nil = null;
        String empty = "";
        String whitespace = "\t\u2003\u001c\r";
        String nbsp = "\u00a0\u2007\u202f";
        String value = "keep";
        String padded = "\t\u2003keep\u2003\r";
        System.out.println(StringUtils.isBlank(nil));
        System.out.println(StringUtils.isBlank(empty));
        System.out.println(StringUtils.isBlank(whitespace));
        System.out.println(StringUtils.isBlank(nbsp));
        System.out.println(StringUtils.isBlank("\u0085"));
        System.out.println(StringUtils.isBlank("\ud800"));
        System.out.println(StringUtils.isNotBlank(whitespace));
        System.out.println(StringUtils.isNotBlank(value));
        System.out.println(StringUtils.isEmpty(nil));
        System.out.println(StringUtils.isEmpty(empty));
        System.out.println(StringUtils.isEmpty(whitespace));
        System.out.println(StringUtils.isNotEmpty(whitespace));
        System.out.println(StringUtils.isNotEmpty(nil));
        Sequence sequence = new Sequence();
        System.out.println(StringUtils.isEmpty(sequence) + ":" + sequence.seen);
        System.out.println(StringUtils.isBlank(sequence) + ":" + sequence.seen);
        System.out.println(StringUtils.defaultIfBlank(whitespace, value) == value);
        System.out.println(StringUtils.defaultIfBlank(nil, nil) == null);
        System.out.println(StringUtils.defaultIfEmpty(whitespace, value) == whitespace);
        System.out.println(StringUtils.defaultIfEmpty(empty, value) == value);
        System.out.println(StringUtils.defaultString(nil) == empty);
        System.out.println(StringUtils.defaultString(value) == value);
        System.out.println(StringUtils.trimToNull(nil) == null);
        System.out.println(StringUtils.trimToEmpty(nil) == empty);
        System.out.println(StringUtils.trimToNull("\u0000\u001f ") == null);
        System.out.println(StringUtils.stripToNull(whitespace) == null);
        System.out.println(StringUtils.stripToEmpty(nil) == empty);
        System.out.println(StringUtils.stripToNull(value) == value);
        System.out.println(StringUtils.stripToEmpty(nbsp) == nbsp);
        System.out.println("[" + StringUtils.trimToEmpty(padded) + "]");
        System.out.println("[" + StringUtils.stripToEmpty(padded) + "]");
        System.out.println(ObjectUtils.defaultIfNull(nil, value) == value);
        System.out.println(ObjectUtils.defaultIfNull(value, empty) == value);
        System.out.println(ObjectUtils.defaultIfNull(nil, nil) == null);
    }
}
