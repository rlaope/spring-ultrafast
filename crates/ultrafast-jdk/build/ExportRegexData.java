import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.reflect.Field;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.IntPredicate;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.regex.PatternSyntaxException;

/** Exports semantic data from the producing JDK, not regex implementation code. */
public class ExportRegexData {
    private static final int LIMIT = Character.MAX_CODE_POINT + 1;
    private static final String[] CATEGORY = ("Cn Lu Ll Lt Lm Lo Mn Me Mc Nd Nl No Zs Zl Zp Cc Cf Co Cs Pd Ps Pe Pc Po Sm Sc Sk So Pi Pf "
            + "L M N Z C P S LC LD L1 all").split(" ");
    private static final String[] BINARY = ("Alphabetic Ideographic Letter Lowercase Uppercase Titlecase Punctuation "
            + "Control White_Space Digit Hex_Digit Join_Control Noncharacter_Code_Point Assigned Word "
            + "Emoji Emoji_Presentation Emoji_Modifier Emoji_Modifier_Base Emoji_Component Extended_Pictographic").split(" ");
    private static final String[] POSIX = "Lower Upper ASCII Alpha Digit Alnum Punct Graph Print Blank Cntrl XDigit Space".split(" ");
    private static final String[] JAVA = ("LowerCase UpperCase TitleCase Digit Defined Letter LetterOrDigit JavaIdentifierStart "
            + "JavaIdentifierPart UnicodeIdentifierStart UnicodeIdentifierPart IdentifierIgnorable SpaceChar Whitespace "
            + "ISOControl Mirrored Alphabetic Ideographic").split(" ");
    private static final int[] FLAGS = {0, 2, 66, 256, 258};
    private static final int[] OFFSETS = new int[LIMIT + 1];
    private static final String ALPHABET;
    static {
        StringBuilder text = new StringBuilder();
        for (int cp = 0; cp < LIMIT; cp++) {
            OFFSETS[cp] = text.length();
            text.appendCodePoint(cp);
            if (cp == Character.MAX_HIGH_SURROGATE) text.append('\0');
        }
        OFFSETS[LIMIT] = text.length();
        ALPHABET = text.toString();
    }

    private final Map<String, Integer> tables = new LinkedHashMap<>();
    private final Map<String, int[]> properties = new TreeMap<>();
    private final Map<String, Integer> scripts = new TreeMap<>();
    private final Map<String, Integer> blocks = new TreeMap<>();

    private static String ranges(IntPredicate member) {
        StringBuilder out = new StringBuilder("&[");
        int start = -1;
        for (int cp = 0; cp <= LIMIT; cp++) {
            if (cp < LIMIT && member.test(cp)) {
                if (start < 0) start = cp;
            } else if (start >= 0) {
                out.append('(').append(start).append(',').append(cp - 1).append("),");
                start = -1;
            }
        }
        return out.append(']').toString();
    }

    private int table(IntPredicate member) {
        String definition = ranges(member);
        return tables.computeIfAbsent(definition, k -> tables.size());
    }

    private static boolean test(Matcher matcher, int cp) {
        int offset = OFFSETS[cp];
        return matcher.region(offset, offset + Character.charCount(cp)).matches();
    }

    private void property(String name, String source) {
        int[] ids = new int[FLAGS.length];
        for (int i = 0; i < FLAGS.length; i++) {
            try {
                Matcher matcher = Pattern.compile(source, FLAGS[i]).matcher(ALPHABET);
                ids[i] = table(cp -> test(matcher, cp));
            } catch (PatternSyntaxException ex) {
                ids[i] = -1;
            }
        }
        for (int id : ids) {
            if (id >= 0) {
                properties.put(name, ids);
                return;
            }
        }
    }

    private void property(String name) {
        property(name, "\\p{" + name + "}");
    }

    // The public lookup APIs accept aliases but do not enumerate them. Read
    // only the alias keys, then call the public APIs to obtain their values.
    private static Iterable<?> aliasKeys(Class<?> type, String field) throws Exception {
        Field aliases = type.getDeclaredField(field);
        aliases.setAccessible(true);
        return ((Map<?, ?>) aliases.get(null)).keySet();
    }

    private void families() throws Exception {
        Map<Character.UnicodeScript, ArrayList<Integer>> scriptPoints = new LinkedHashMap<>();
        Map<Character.UnicodeBlock, ArrayList<Integer>> blockPoints = new LinkedHashMap<>();
        for (int cp = 0; cp < LIMIT; cp++) {
            scriptPoints.computeIfAbsent(Character.UnicodeScript.of(cp), k -> new ArrayList<>()).add(cp);
            var block = Character.UnicodeBlock.of(cp);
            if (block != null) blockPoints.computeIfAbsent(block, k -> new ArrayList<>()).add(cp);
        }
        Map<Character.UnicodeScript, Integer> scriptIds = new LinkedHashMap<>();
        for (var entry : scriptPoints.entrySet()) {
            scriptIds.put(entry.getKey(), pointTable(entry.getValue()));
        }
        Map<Character.UnicodeBlock, Integer> blockIds = new LinkedHashMap<>();
        for (var entry : blockPoints.entrySet()) {
            blockIds.put(entry.getKey(), pointTable(entry.getValue()));
        }
        for (var script : Character.UnicodeScript.values()) {
            scripts.put(script.name(), scriptIds.getOrDefault(script, -1));
        }
        for (Object key : aliasKeys(Character.UnicodeScript.class, "aliases")) {
            String alias = key.toString();
            scripts.put(alias, scriptIds.getOrDefault(Character.UnicodeScript.forName(alias), -1));
        }
        for (Object key : aliasKeys(Character.UnicodeBlock.class, "map")) {
            String alias = key.toString();
            blocks.put(alias, blockIds.getOrDefault(Character.UnicodeBlock.forName(alias), -1));
        }
    }

    private int pointTable(ArrayList<Integer> points) {
        StringBuilder out = new StringBuilder("&[");
        int start = points.get(0), last = start;
        for (int cp : points) {
            if (cp > last + 1) {
                out.append('(').append(start).append(',').append(last).append("),");
                start = cp;
            }
            last = cp;
        }
        String definition = out.append('(').append(start).append(',').append(last).append("),]").toString();
        return tables.computeIfAbsent(definition, k -> tables.size());
    }

    private static void aliases(BufferedWriter writer, String name, Map<String, Integer> values) throws IOException {
        writer.write("pub(super) static " + name + ": &[(&str, i32)] = &[\n");
        for (var entry : values.entrySet()) writer.write("(\"" + entry.getKey() + "\"," + entry.getValue() + "),\n");
        writer.write("];\n");
    }

    private void write(Path output) throws Exception {
        for (String name : CATEGORY) property(name);
        for (String name : BINARY) property("Is" + name.toUpperCase(Locale.ROOT), "\\p{Is" + name + "}");
        for (String name : POSIX) property(name);
        for (String name : JAVA) property("java" + name);
        property("@d", "\\d");
        property("@s", "\\s");
        property("@w", "\\w");
        property("@legacy", "[\\p{javaLetterOrDigit}_]");
        families();
        try (var writer = Files.newBufferedWriter(output)) {
            writer.write("pub(super) const JDK_FEATURE: u32 = " + Runtime.version().feature() + ";\n");
            writer.write("pub(super) static RANGES: &[&[(u32,u32)]] = &[\n");
            for (String table : tables.keySet()) writer.write(table + ",\n");
            writer.write("];\npub(super) static PROPERTIES: &[(&str, [i32;5])] = &[\n");
            for (var entry : properties.entrySet()) {
                writer.write("(\"" + entry.getKey() + "\",[");
                for (int id : entry.getValue()) writer.write(id + ",");
                writer.write("]),\n");
            }
            writer.write("];\n");
            aliases(writer, "SCRIPTS", scripts);
            aliases(writer, "BLOCKS", blocks);
            writer.write("pub(super) static CASE: &[(u32,u32,u32)] = &[\n");
            for (int cp = 0; cp < LIMIT; cp++) {
                int upper = Character.toUpperCase(cp), fold = Character.toLowerCase(upper);
                if (cp != upper || cp != fold) writer.write("(" + cp + "," + upper + "," + fold + "),\n");
            }
            writer.write("];\n");
        }
        try (var writer = Files.newBufferedWriter(output.resolveSibling("regex_names.tsv"))) {
            for (int cp = 0; cp < LIMIT; cp++) {
                String name = Character.getName(cp);
                if (name != null && Character.codePointOf(name) == cp) writer.write(name + "\t" + cp + "\n");
            }
        }
    }

    public static void main(String[] args) throws Exception {
        new ExportRegexData().write(Path.of(args[0]));
    }
}
