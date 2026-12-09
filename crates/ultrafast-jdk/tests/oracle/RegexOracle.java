import java.nio.file.Files;
import java.nio.file.Path;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.regex.PatternSyntaxException;

/** OpenJDK differential oracle; the native executable never invokes this class. */
public class RegexOracle {
    private static String fromUnits(String encoded) {
        if ((encoded.length() & 3) != 0) throw new IllegalArgumentException(encoded);
        char[] units = new char[encoded.length() / 4];
        for (int i = 0; i < units.length; i++) {
            units[i] = (char) Integer.parseInt(encoded.substring(i * 4, i * 4 + 4), 16);
        }
        return new String(units);
    }

    private static String units(String value) {
        if (value == null) return "-";
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < value.length(); i++) {
            for (int shift = 12; shift >= 0; shift -= 4) {
                out.append(Character.forDigit((value.charAt(i) >>> shift) & 15, 16));
            }
        }
        return out.toString();
    }

    private static void match(StringBuilder out, Matcher matcher) {
        for (int group = 0; group <= matcher.groupCount(); group++) {
            out.append(':').append(matcher.start(group)).append(',').append(matcher.end(group));
            out.append(',').append(units(matcher.group(group)));
        }
    }

    private static String run(String row, boolean execute) {
        String[] fields = row.split("\t", -1);
        int flags = Integer.parseInt(fields[0]);
        String source = fromUnits(fields[1]);
        String input = fromUnits(fields[2]);
        try {
            Pattern pattern = Pattern.compile(source, flags);
            Matcher matcher = pattern.matcher(input);
            StringBuilder out = new StringBuilder("OK\t");
            out.append(pattern.flags()).append('\t').append(matcher.groupCount());
            if (execute) {
                out.append('\t');
                if (matcher.matches()) match(out, matcher);
                out.append('\t');
                matcher.reset();
                while (matcher.find()) {
                    match(out, matcher);
                    out.append(';');
                }
                for (int limit : new int[] { 0, -1, 2 }) {
                    out.append('\t');
                    for (String part : pattern.split(input, limit)) {
                        out.append(units(part)).append(';');
                    }
                }
            }
            return out.toString();
        } catch (PatternSyntaxException ex) {
            return "ERROR\t" + ex.getIndex() + "\t" + units(ex.getDescription());
        } catch (IllegalArgumentException ex) {
            return "FLAGS\t" + units(ex.getMessage());
        }
    }

    public static void main(String[] args) throws Exception {
        boolean execute = args[0].equals("match");
        System.out.println(Runtime.version().feature());
        for (String row : Files.readAllLines(Path.of(args[1]))) {
            System.out.println(run(row, execute));
        }
    }
}
