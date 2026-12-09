import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.regex.PatternSyntaxException;

public class RegexProbe {
    static void units(String s) {
        if (s == null) {
            System.out.println("<null>");
            return;
        }
        for (int i = 0; i < s.length(); i++) System.out.print((int) s.charAt(i) + ",");
        System.out.println();
    }

    static void parts(String[] parts) {
        System.out.println(parts.length);
        for (String part : parts) units(part);
    }

    static void state(Matcher m) {
        System.out.println(m.start() + ":" + m.end());
        for (int i = 0; i <= m.groupCount(); i++) {
            System.out.println(m.start(i) + ":" + m.end(i));
            units(m.group(i));
        }
        units(m.group());
    }

    static class View implements CharSequence {
        String text;
        boolean blocked;
        int failAt = -1;
        RuntimeException original = new RuntimeException("charAt failure");

        View(String text) { this.text = text; }
        public int length() { return text.length(); }
        public char charAt(int i) {
            if (i == failAt) throw original;
            // An unrelated matcher can reenter the same translated heap.
            if (blocked && !"ω".matches("\\p{IsGreek}")) throw original;
            return text.charAt(i);
        }
        public CharSequence subSequence(int first, int last) {
            char[] result = new char[last - first];
            for (int i = 0; i < result.length; i++) result[i] = text.charAt(first + i);
            return new String(result);
        }
        public String toString() { return "not the input string"; }
    }

    static void replacements() {
        String input = "b αb";
        String regex = "(?<letter>α)?(b)";
        units(input.replaceAll(regex, "${letter}:$2:$0:$02:$00:\\$:\\\\"));
        units(Pattern.compile(regex).matcher(input).replaceAll("<$01>"));
        String noMatch = new String(new char[] {'n', 'o'});
        System.out.println(noMatch.replaceAll("a", "$") == noMatch);
        for (String bad : new String[] {"$", "\\", "$x", "${}", "${a", "${1}", "${_}", "${missing}", "$9"}) {
            try { units(input.replaceAll(regex, bad)); }
            catch (RuntimeException ex) {
                units(ex.getClass().getName());
                units(ex.getMessage());
            }
        }
    }

    public static void main(String[] args) {
        System.out.println(Pattern.COMMENTS + ":" + Pattern.DOTALL + ":" + Pattern.LITERAL + ":"
                + Pattern.MULTILINE + ":" + Pattern.UNICODE_CASE + ":" + Pattern.UNICODE_CHARACTER_CLASS
                + ":" + Pattern.UNIX_LINES);
        System.out.println(Pattern.compile("\\w+", Pattern.UNICODE_CHARACTER_CLASS).matcher("α١").matches());
        String raw = new String(new char[] {'\ud83d', '\ude00', '\ud800', 'A', 'a'});
        Pattern p = Pattern.compile("(?<astral>😀)?(\\x{d800})|Aa", Pattern.CASE_INSENSITIVE);
        units(p.pattern());
        System.out.println(p.flags());
        Matcher m = p.matcher(raw);
        try { m.group(); }
        catch (IllegalStateException ex) { units(ex.getMessage()); }
        System.out.println(m.find()); state(m);
        System.out.println(m.start("astral") + ":" + m.end("astral"));
        units(m.group("astral"));
        System.out.println(m.find()); state(m);
        try { m.start("absent"); }
        catch (IllegalArgumentException ex) { units(ex.getMessage()); }
        try { m.end(4); }
        catch (IndexOutOfBoundsException ex) { units(ex.getMessage()); }
        System.out.println(m.find());
        System.out.println(m.reset() == m);
        System.out.println(m.find(2)); state(m);
        System.out.println(m.reset("aa").matches()); state(m);

        Matcher empty = Pattern.compile("").matcher("😀");
        while (empty.find()) state(empty);
        state(empty);
        Matcher previous = Pattern.compile("\\G.").matcher("abc");
        System.out.println(previous.find(1)); state(previous);
        System.out.println(previous.find()); state(previous);

        View view = new View("ab");
        Matcher live = Pattern.compile("(?<a>a)(b)").matcher(view);
        view.blocked = true;
        System.out.println(live.matches());
        view.text = "cd";
        units(live.group(1));
        System.out.println(live.reset().matches());
        view.failAt = 1;
        System.out.println(Pattern.compile("^a").matcher(view).find());
        try { Pattern.compile(".x").matcher(view).find(); }
        catch (RuntimeException ex) { System.out.println(ex == view.original); }

        System.out.println("e\u0301".matches("(?c)[é]"));
        System.out.println(Pattern.compile("é", Pattern.CANON_EQ).matcher("e\u0301").matches());
        String jwt = "abc-def.xyz_2.sig";
        String segment = "[\\w_\\-]+";
        String formatted = String.format("^(%s\\.)(%s\\.)(%s)$", segment, segment, segment);
        System.out.println(Pattern.compile(formatted).matcher(jwt).matches());
        parts(jwt.split("\\."));
        units("A B-C".replaceAll("[ -]", "_"));
        parts("😀".split(""));
        parts("a;".split(";", -1));
        parts(";a;;".split(";", 2));
        parts(Pattern.compile("-").split("a-"));
        parts(Pattern.compile("-").split(new View("a-"), -1));
        replacements();
        try { Pattern.compile(null, 512); }
        catch (IllegalArgumentException ex) { units(ex.getMessage()); }
        try { Pattern.compile(null); }
        catch (NullPointerException ex) { units(((RuntimeException) ex).getMessage()); }
        try { p.matcher(null); }
        catch (NullPointerException ex) { units(((RuntimeException) ex).getMessage()); }
        try { p.matcher("a").group((String) null); }
        catch (NullPointerException ex) { units(((RuntimeException) ex).getMessage()); }
        try { p.matcher("a").find(-1); }
        catch (IndexOutOfBoundsException ex) { units(ex.getMessage()); }
        try { Pattern.compile("[a-"); }
        catch (PatternSyntaxException ex) {
            System.out.println(ex.getIndex());
            units(ex.getDescription());
            units(ex.getPattern());
            units(ex.getMessage());
        }
    }
}
