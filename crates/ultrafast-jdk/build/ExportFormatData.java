import java.io.BufferedWriter;
import java.nio.file.Files;
import java.nio.file.Path;
import java.text.DecimalFormatSymbols;
import java.util.Locale;
import java.util.Map;
import java.util.TreeMap;

/** Exports only public number-format symbols from the selected build JDK. */
public class ExportFormatData {
    public static void main(String[] args) throws Exception {
        Map<String, DecimalFormatSymbols> locales = new TreeMap<>();
        for (Locale locale : DecimalFormatSymbols.getAvailableLocales()) {
            locales.put(locale.toLanguageTag(), DecimalFormatSymbols.getInstance(locale));
        }
        try (BufferedWriter out = Files.newBufferedWriter(Path.of(args[0]))) {
            out.write("const NUMBER_SYMBOLS: &[(&str, Symbols)] = &[\n");
            for (var entry : locales.entrySet()) {
                var symbols = entry.getValue();
                out.write("    (\"" + entry.getKey() + "\", Symbols { zero: "
                        + (int) symbols.getZeroDigit() + ", group: "
                        + (int) symbols.getGroupingSeparator() + ", point: "
                        + (int) symbols.getDecimalSeparator() + " }),\n");
            }
            out.write("];\n");
        }
    }
}
