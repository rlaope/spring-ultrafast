// Build-time extraction of OpenJDK Unicode and word-segmentation data. The
// private classes are read only in this tool; the executable runs in Rust.
import java.io.PrintWriter;
import java.lang.reflect.Array;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.text.BreakIterator;
import java.util.ArrayList;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;

class ExportCaseData {
    static final String RULE = "sun.text.RuleBasedBreakIterator";
    static final String DICTIONARY = "sun.text.DictionaryBasedBreakIterator";

    public static void main(String[] args) throws Exception {
        try (var out = new PrintWriter(Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8))) {
            writeCase(out);
            writeWordRules(out);
            if (out.checkError()) throw new java.io.IOException("Writing " + args[0]);
        }
    }

    static Field field(String owner, String name) throws Exception {
        Field field = Class.forName(owner).getDeclaredField(name);
        field.setAccessible(true);
        return field;
    }

    static Method method(String owner, String name, Class<?>... parameters) throws Exception {
        Method method = Class.forName(owner).getDeclaredMethod(name, parameters);
        method.setAccessible(true);
        return method;
    }

    static void units(PrintWriter out, String text) {
        out.print("&[");
        for (int i = 0; i < text.length(); i++) out.print((int) text.charAt(i) + ",");
        out.print("]");
    }

    static void writeCase(PrintWriter out) throws Exception {
        var cased = method("java.lang.ConditionalSpecialCasing", "isCased", int.class);
        var softDotted = method("java.lang.ConditionalSpecialCasing", "isSoftDotted", int.class);
        var combining = method("sun.text.Normalizer", "getCombiningClass", int.class);
        var upperScan = method("java.lang.Character", "toUpperCaseEx", int.class);
        out.println("pub(super) static LOCALE_DEFAULTS: [[&[u16]; 5]; 3] = [");
        for (Locale locale : new Locale[] {Locale.getDefault(), Locale.getDefault(Locale.Category.DISPLAY),
                Locale.getDefault(Locale.Category.FORMAT)}) {
            out.print("[");
            for (String text : new String[] {locale.getLanguage(), locale.getScript(), locale.getCountry(),
                    locale.getVariant(), locale.stripExtensions().equals(locale) ? "" : extensions(locale)}) {
                units(out, text);
                out.print(",");
            }
            out.println("],");
        }
        out.println("];");
        out.println("pub(super) const CONCAT_LOCALE_HASH: bool = "
                + (new Locale("en", "").hashCode() == "en".hashCode()) + ";");
        out.println("pub(super) const LEGACY_ISO: bool = " + new Locale("he").getLanguage().equals("iw") + ";");
        out.println("static CASE_MAP: &[CaseMap] = &[");
        for (int cp = 0; cp <= Character.MAX_CODE_POINT; cp++) {
            if (cp >= Character.MIN_SURROGATE && cp <= Character.MAX_SURROGATE) continue;
            String one = new String(Character.toChars(cp));
            String lower = one.toLowerCase(Locale.ROOT);
            String upper = one.toUpperCase(Locale.ROOT);
            if (lower.equals(one) && upper.equals(one)) continue;
            out.print("(" + cp + ",");
            units(out, lower.equals(one) ? "" : lower);
            out.print(",");
            units(out, upper.equals(one) ? "" : upper);
            out.println("),");
        }
        out.println("];");
        out.println("static CASE_CONTEXT: &[(u32, u8)] = &[");
        int previous = -1;
        for (int cp = 0; cp <= Character.MAX_CODE_POINT; cp++) {
            int cc = (int) combining.invoke(null, cp);
            int flags = cc == 0 ? 0 : cc == 230 ? 1 : 2;
            if ((boolean) cased.invoke(null, cp)) flags |= 4;
            if ((boolean) softDotted.invoke(null, cp)) flags |= 8;
            if (cp <= Character.MAX_VALUE && (int) upperScan.invoke(null, cp) != cp) flags |= 16;
            if (flags == previous) continue;
            out.println("(" + cp + "," + flags + "),");
            previous = flags;
        }
        out.println("];");
    }

    static String extensions(Locale locale) {
        var result = new StringBuilder();
        // Java lists private use last, irrespective of the other keys.
        var keys = new java.util.TreeSet<>(locale.getExtensionKeys());
        boolean privateUse = keys.remove('x');
        var ordered = new ArrayList<>(keys);
        if (privateUse) ordered.add('x');
        for (char key : ordered) {
            if (!result.isEmpty()) result.append('-');
            result.append(key).append('-').append(locale.getExtension(key));
        }
        return result.toString();
    }

    static void writeWordRules(PrintWriter out) throws Exception {
        var base = BreakIterator.getWordInstance(Locale.ROOT);
        var models = new ArrayList<BreakIterator>();
        models.add(base);
        var indexes = new TreeMap<String, Integer>();
        for (var locale : BreakIterator.getAvailableLocales()) {
            var rules = BreakIterator.getWordInstance(locale);
            var langRules = BreakIterator.getWordInstance(new Locale(locale.getLanguage()));
            if (!rules.equals(langRules)) {
                throw new IllegalStateException("Word rules need a region/script key for " + locale);
            }
            int index = models.indexOf(rules);
            if (index < 0) {
                index = models.size();
                models.add(rules);
            }
            if (index != 0) indexes.put(locale.getLanguage(), index);
        }
        out.println("static WORD_LANGS: &[(&str, usize)] = &[");
        for (Map.Entry<String, Integer> entry : indexes.entrySet()) {
            if (!entry.getKey().matches("[a-z]+")) throw new IllegalStateException(entry.getKey());
            out.println("(\"" + entry.getKey() + "\"," + entry.getValue() + "),");
        }
        out.println("];\nstatic WORD_RULES: &[WordRules] = &[");
        for (var model : models) writeWordModel(out, model);
        out.println("];");
    }

    static void writeWordModel(PrintWriter out, BreakIterator model) throws Exception {
        boolean dictionary = model.getClass().getName().equals(DICTIONARY);
        if (!dictionary && !model.getClass().getName().equals(RULE)) {
            throw new IllegalStateException("Unknown OpenJDK word iterator " + model.getClass());
        }
        Class<?> rule = Class.forName(RULE);
        var category = java.lang.invoke.MethodHandles.privateLookupIn(rule, java.lang.invoke.MethodHandles.lookup())
                .unreflectSpecial(method(RULE, "lookupCategory", int.class), rule).bindTo(model);
        out.println("WordRules { categories: &[");
        int previous = Integer.MIN_VALUE;
        for (int cp = 0; cp <= Character.MAX_CODE_POINT; cp++) {
            int value;
            try {
                value = (int) category.invokeExact(cp);
            } catch (Throwable failure) {
                throw new IllegalStateException("Reading JDK word categories", failure);
            }
            if (value == previous) continue;
            out.println("(" + cp + "," + value + "),");
            previous = value;
        }
        out.println("], columns: " + field(RULE, "numCategories").getInt(model) + ",");
        array(out, "forward", field(RULE, "stateTable").get(model));
        array(out, "backward", field(RULE, "backwardsStateTable").get(model));
        array(out, "accept", field(RULE, "endStates").get(model));
        array(out, "lookahead", field(RULE, "lookaheadStates").get(model));
        if (dictionary) {
            out.println("dictionary: Some(Dictionary {");
            array(out, "uses_category", field(DICTIONARY, "categoryFlags").get(model));
            writeDictionary(out, field(DICTIONARY, "dictionary").get(model));
            out.println("}),");
        } else {
            out.println("dictionary: None,");
        }
        out.println("},");
    }

    static void array(PrintWriter out, String name, Object values) {
        out.println(name + ": &[");
        for (int i = 0; i < Array.getLength(values); i++) {
            out.print(Array.get(values, i) + ",");
            if (i % 32 == 31) out.println();
        }
        out.println("],");
    }

    static void writeDictionary(PrintWriter out, Object dictionary) throws Exception {
        String owner = dictionary.getClass().getName();
        var charColumn = field(owner, "columnMap").get(dictionary);
        var supplementaryColumn = field(owner, "supplementaryCharColumnMap").get(dictionary);
        var columnBmp = method(charColumn.getClass().getName(), "elementAt", char.class);
        var columnSupplementary = method(supplementaryColumn.getClass().getName(), "getValue", int.class);
        out.println("columns: &[");
        int previous = Integer.MIN_VALUE;
        for (int cp = 0; cp <= Character.MAX_CODE_POINT; cp++) {
            int col = cp < Character.MIN_SUPPLEMENTARY_CODE_POINT
                    ? (byte) columnBmp.invoke(charColumn, (char) cp)
                    : (int) columnSupplementary.invoke(supplementaryColumn, cp);
            if (col == previous) continue;
            if (col < 0) throw new IllegalStateException("Negative dictionary column " + col);
            out.println("(" + cp + "," + col + "),");
            previous = col;
        }
        out.println("], edges: &[");
        var next = method(owner, "getNextState", int.class, int.class);
        int rows = ((short[]) field(owner, "rowIndex").get(dictionary)).length;
        int cols = field(owner, "numCols").getInt(dictionary);
        for (int row = 0; row < rows; row++) {
            out.print("&[");
            for (int col = 0; col < cols; col++) {
                short target = (short) next.invoke(dictionary, row, col);
                if (target != 0) out.print("(" + col + "," + target + "),");
            }
            out.println("],");
        }
        out.println("],");
    }
}
