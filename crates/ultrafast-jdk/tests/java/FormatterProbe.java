import java.math.BigDecimal;
import java.util.Formattable;
import java.util.Formatter;
import java.util.IllegalFormatException;
import java.util.Locale;

public class FormatterProbe {
    static final class Printed {
        public String toString() {
            System.out.println("toString");
            return "é😀ß";
        }
    }

    static final class Own implements Formattable {
        public void formatTo(Formatter out, int flags, int width, int precision) {
            out.format("<%d/%d/%d>", flags, width, precision);
        }
    }

    static final class Broken implements Formattable {
        final RuntimeException failure = new RuntimeException("callback");

        public void formatTo(Formatter out, int flags, int width, int precision) {
            out.format("inner");
            throw failure;
        }
    }

    static void units(String value) {
        for (int i = 0; i < value.length(); i++) System.out.print((int) value.charAt(i) + ",");
        System.out.println();
    }

    static void probe(String format, Object[] args) {
        try {
            units(String.format(format, args));
        } catch (IllegalFormatException ex) {
            System.out.println(ex.getClass().getSimpleName() + ": " + ex.getMessage());
        } catch (NullPointerException ex) {
            System.out.println("NPE: " + ((Throwable) ex).getMessage());
        }
    }

    public static void main(String[] args) {
        Locale before = Locale.getDefault();
        Locale.setDefault(Locale.ROOT);
        probe("%3$s %1$+,010d %<d %2$#08X %% %n", new Object[] { 1234, (byte) -1, "content" });
        probe("%2$s-%s-%<s-%s", new Object[] { "first", "second" });
        probe("%.2s / %S / %s %b %B", new Object[] { new Printed(), new Printed(), null, 0, false });
        probe("[%#-10.3S] %s", new Object[] { new Own(), new Own() });
        probe("%c %C %c %5c", new Object[] { 0x1f600, 'é', '\ud800', null });
        probe("%+010.2f %(,.2f %.2f %.2f %#.0f", new Object[] {
                BigDecimal.valueOf(1005, 3), BigDecimal.valueOf(-12345, 1),
                BigDecimal.valueOf(2675, 3), BigDecimal.valueOf(-1, 3), BigDecimal.valueOf(1, 0) });
        probe("%s / %d / %x / %f / %c / %b", null);
        probe(null, new Object[0]);
        probe("%d", new Object[] { "a" });
        probe("%c", new Object[] { -1 });
        probe("%d", new Object[0]);
        probe("%<s", new Object[] { "a" });
        probe("%0$s", new Object[] { "a" });
        probe("%999999999999$s", new Object[] { "a" });
        probe("%--s", new Object[] { "a" });
        probe("%#s", new Object[] { "a" });
        probe("%#s", new Object[] { null });
        probe("%-s", new Object[] { "a" });
        probe("%+ d", new Object[] { 1 });
        probe("%.2d", new Object[] { 1 });
        probe("%5n", new Object[0]);
        probe("%4.3%", new Object[0]);
        probe("%s %q", new Object[] { new Printed() });
        probe("ok %", new Object[0]);
        probe("%0$", new Object[0]);
        probe("%2$-6s", new Object[] { "x" });
        probe("%0c", new Object[] { 65 });
        String dynamic = "%s".concat("/%d");
        probe(dynamic, new Object[] { "a", 123 });
        Formatter failed = new Formatter();
        Broken broken = new Broken();
        try {
            failed.format("prefix %s suffix", broken);
        } catch (RuntimeException ex) {
            System.out.println(ex == broken.failure);
        }
        units(failed.toString());
        Locale ar = new Locale("ar", "EG");
        Locale.setDefault(ar);
        probe("%+,015d %010.2f", new Object[] { 12345, BigDecimal.valueOf(-1235, 1) });
        units(String.format((Locale) null, "%,d %.2f", 12345, BigDecimal.valueOf(125, 2)));
        Locale.setDefault(new Locale("tr", "TR"));
        units(String.format((Locale) null, "%S", "i"));
        Locale.setDefault(ar);
        Formatter kept = new Formatter(ar);
        kept.format("%s", "before");
        kept.format("%s %.2f", new Own(), BigDecimal.valueOf(15, 1));
        units(kept.toString());
        System.out.println(kept.locale() == ar);
        System.out.println(new Formatter().locale() == ar);
        probe("%d %+#x %h", new Object[] {
                java.math.BigInteger.valueOf(-129), java.math.BigInteger.valueOf(-129), "a" });
        Locale.setDefault(before);
    }
}
