import java.io.BufferedWriter;
import java.io.IOException;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.file.Files;
import java.nio.file.Path;
import java.text.Normalizer;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;
import java.util.TreeSet;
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
            + "Control White_Space WhiteSpace Digit Hex_Digit HexDigit Join_Control JoinControl Noncharacter_Code_Point NoncharacterCodePoint Assigned Word "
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

    private static MethodHandle accessor(Class<?> owner, String name) throws Exception {
        Method method = owner.getDeclaredMethod(name, int.class);
        method.setAccessible(true);
        return MethodHandles.lookup().unreflect(method);
    }

    // Grapheme properties are not exposed by Character. Export classifications
    // only; the Rust implementation applies the Unicode boundary rules.
    private static void graphemes(BufferedWriter writer) throws Throwable {
        Class<?> gcb;
        Class<?> incb = null;
        try {
            gcb = Class.forName("jdk.internal.util.regex.Grapheme");
            try {
                incb = Class.forName("jdk.internal.util.regex.IndicConjunctBreak");
            } catch (ClassNotFoundException ignored) {
                // This JDK predates the Indic conjunct boundary rule.
            }
        } catch (ClassNotFoundException ignored) {
            gcb = Class.forName("java.util.regex.Grapheme");
        }
        String[] types = ("OTHER CR LF CONTROL EXTEND ZWJ RI PREPEND SPACINGMARK L V T LV LVT EXTENDED_PICTOGRAPHIC").split(" ");
        int[] translation = new int[types.length];
        for (int i = 0; i < types.length; i++) {
            Field field = gcb.getDeclaredField(types[i]);
            field.setAccessible(true);
            translation[field.getInt(null)] = i;
        }
        MethodHandle grapheme = accessor(gcb, "getType");
        MethodHandle consonant = incb == null ? null : accessor(incb, "isConsonant");
        MethodHandle extend = incb == null ? null : accessor(incb, "isExtend");
        MethodHandle linker = incb == null ? null : accessor(incb, "isLinker");
        writer.write("pub(super) static GRAPHEME: &[(u32,u32,u8)] = &[\n");
        int start = 0, previous = 0;
        for (int cp = 0; cp <= LIMIT; cp++) {
            int value = 0;
            if (cp < LIMIT) {
                value = translation[(int) grapheme.invokeExact(cp)];
                if (consonant != null) {
                    if ((boolean) consonant.invokeExact(cp)) value |= 16;
                    if ((boolean) extend.invokeExact(cp)) value |= 32;
                    if ((boolean) linker.invokeExact(cp)) value |= 64;
                }
            }
            if (value != previous) {
                if (previous != 0) writer.write("(" + start + "," + (cp - 1) + "," + previous + "),\n");
                previous = value;
                start = cp;
            }
        }
        writer.write("];\n");
    }

    private static void normalization(BufferedWriter writer) throws Throwable {
        MethodHandle combiningClass = accessor(Class.forName("jdk.internal.icu.lang.UCharacter"), "getCombiningClass");
        writer.write("pub(super) static COMBINING: &[(u32,u8)] = &[\n");
        for (int cp = 0; cp < LIMIT; cp++) {
            int value = (int) combiningClass.invokeExact(cp);
            if (value != 0) writer.write("(" + cp + "," + value + "),\n");
        }
        writer.write("];\npub(super) static DECOMPOSE: &[(u32,&[u32])] = &[\n");
        Map<Long, Integer> compose = new TreeMap<>();
        for (int cp = 0; cp < LIMIT; cp++) {
            if (!Character.isDefined(cp)) continue;
            String scalar = Character.toString(cp);
            String nfd = Normalizer.normalize(scalar, Normalizer.Form.NFD);
            if (nfd.equals(scalar)) continue;
            int[] points = nfd.codePoints().toArray();
            writer.write("(" + cp + ",&[");
            for (int c : points) writer.write(c + ",");
            writer.write("]),\n");
            for (int split = 1; split < points.length; split++) {
                String left = Normalizer.normalize(new String(points, 0, split), Normalizer.Form.NFC);
                String right = Normalizer.normalize(new String(points, split, points.length - split), Normalizer.Form.NFC);
                if (left.codePointCount(0, left.length()) == 1 && right.codePointCount(0, right.length()) == 1
                        && Normalizer.normalize(left + right, Normalizer.Form.NFC).equals(scalar)) {
                    compose.put(((long) left.codePointAt(0) << 21) | right.codePointAt(0), cp);
                }
            }
        }
        writer.write("];\npub(super) static COMPOSE: &[(u64,u32)] = &[\n");
        for (var pair : compose.entrySet()) writer.write("(" + pair.getKey() + "," + pair.getValue() + "),\n");
        writer.write("];\n");
    }

    private static void casePeers(BufferedWriter writer, Map<Integer, TreeSet<Integer>> groups) throws IOException {
        Map<Integer, TreeSet<Integer>> single = new TreeMap<>();
        Map<Integer, TreeSet<Integer>> range = new TreeMap<>();
        for (var group : groups.values()) {
            for (int target : group) {
                String escape = "\\x{" + Integer.toHexString(target) + "}";
                int flags = Pattern.CASE_INSENSITIVE | Pattern.UNICODE_CASE;
                Matcher literal = Pattern.compile(escape, flags).matcher(ALPHABET);
                Matcher singletonRange = Pattern.compile("[" + escape + "-" + escape + "]", flags).matcher(ALPHABET);
                for (int cp : group) {
                    if (cp == target) continue;
                    if (test(literal, cp)) single.computeIfAbsent(target, k -> new TreeSet<>()).add(cp);
                    if (test(singletonRange, cp)) range.computeIfAbsent(cp, k -> new TreeSet<>()).add(target);
                }
            }
        }
        peerTable(writer, "SINGLE_PEERS", single);
        peerTable(writer, "RANGE_PEERS", range);
    }

    private static void peerTable(BufferedWriter writer, String name, Map<Integer, TreeSet<Integer>> peers) throws IOException {
        writer.write("pub(super) static " + name + ": &[(u32,&[u32])] = &[\n");
        for (var entry : peers.entrySet()) {
            writer.write("(" + entry.getKey() + ",&[");
            for (int cp : entry.getValue()) writer.write(cp + ",");
            writer.write("]),\n");
        }
        writer.write("];\n");
    }

    private void write(Path output) throws Throwable {
        for (String name : CATEGORY) property(name);
        for (String name : BINARY) property("Is" + name.toUpperCase(Locale.ROOT), "\\p{Is" + name + "}");
        for (String name : POSIX) {
            property(name);
            property("Is" + name.toUpperCase(Locale.ROOT), "\\p{Is" + name + "}");
        }
        for (String name : JAVA) property("java" + name);
        property("@d", "\\d");
        property("@s", "\\s");
        property("@w", "\\w");
        property("@legacy", "[\\p{javaLetterOrDigit}_]");
        families();
        try (var writer = Files.newBufferedWriter(output)) {
            writer.write("pub(super) const JDK_FEATURE: u32 = " + Runtime.version().feature() + ";\n");
            writer.write("pub(super) const LEGACY_CANONICAL_CLASS: bool = "
                    + !Pattern.compile("[a]", Pattern.CANON_EQ).matcher("a\u0301").find() + ";\n");
            try {
                Pattern.compile("[a-");
                throw new AssertionError("Unexpected accepted range");
            } catch (PatternSyntaxException ex) {
                writer.write("pub(super) const LEGACY_CLASS_RANGE: bool = "
                        + ex.getDescription().equals("Unclosed character class") + ";\n");
            }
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
            writer.write("pub(super) static CASE_FOLD: &[(u32,u32)] = &[\n");
            Map<Integer, TreeSet<Integer>> groups = new TreeMap<>();
            for (int cp = 0; cp < LIMIT; cp++) {
                int upper = Character.toUpperCase(cp), fold = Character.toLowerCase(upper);
                if (cp != fold) writer.write("(" + cp + "," + fold + "),\n");
                if (cp != fold || cp != upper) {
                    var group = groups.computeIfAbsent(fold, k -> new TreeSet<>());
                    group.add(cp);
                    group.add(upper);
                    group.add(fold);
                }
            }
            writer.write("];\n");
            casePeers(writer, groups);
            graphemes(writer);
            normalization(writer);
        }
        try (var writer = Files.newBufferedWriter(output.resolveSibling("regex_names.tsv"))) {
            for (int cp = 0; cp < LIMIT; cp++) {
                String name = Character.getName(cp);
                if (name != null && Character.codePointOf(name) == cp) writer.write(name + "\t" + cp + "\n");
            }
        }
    }

    public static void main(String[] args) throws Throwable {
        new ExportRegexData().write(Path.of(args[0]));
    }
}
