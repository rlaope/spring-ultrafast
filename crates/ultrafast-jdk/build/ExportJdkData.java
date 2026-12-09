// Export data from the same JDK that attributes the input sources.
// This build-time tool is not linked into an application or invoked at runtime.
import java.io.IOException;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.time.Instant;
import java.time.ZoneId;
import java.time.zone.ZoneRules;
import java.time.zone.ZoneRulesProvider;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.TreeSet;
import java.util.stream.Stream;

class ExportJdkData {
    public static void main(String[] args) throws IOException {
        try (var output = new PrintWriter(Files.newBufferedWriter(Path.of(args[1]), StandardCharsets.UTF_8))) {
            switch (args[0]) {
                case "case" -> writeCase(output);
                case "hash" -> {
                    // At 12 members the older collection constructor rounds up
                    // to a 32-bucket table. In a 16-bucket table, 16 and 0 share
                    // the first bucket and retain their insertion order there.
                    var values = List.of(16, 0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10);
                    int first = new HashSet<>(values).iterator().next();
                    if (first != 16 && first != 0) throw new IllegalStateException("Unrecognized JDK HashSet sizing");
                    output.println(first == 16);
                }
                case "sort" -> {
                    // Older OpenJDKs link the previous stage before checking
                    // for null; newer ones validate before the superclass call.
                    var stream = Stream.of("value");
                    try {
                        stream.sorted(null);
                        throw new IllegalStateException("JDK sorted accepted a null comparator");
                    } catch (NullPointerException expected) {
                        boolean links;
                        try {
                            stream.findFirst();
                            links = false;
                        } catch (IllegalStateException consumed) {
                            links = true;
                        }
                        output.println(links);
                    }
                }
                case "zone" -> writeZones(output);
                default -> throw new IllegalArgumentException(args[0]);
            }
            if (output.checkError()) {
                throw new IOException("Could not write JDK data to " + args[1]);
            }
        }
    }

    private static void writeCase(PrintWriter output) {
        output.println("&[");
        for (int cp = 0; cp <= Character.MAX_CODE_POINT; cp++) {
            int folded = Character.toLowerCase(Character.toUpperCase(cp));
            if (folded != cp) {
                output.printf(Locale.ROOT, "    (0x%x, 0x%x),%n", cp, folded);
            }
        }
        output.println("]");
    }

    private static void writeZones(PrintWriter out) {
        var version = ZoneRulesProvider.getVersions("Europe/Paris").lastKey();
        if (!version.matches("[0-9]{4}[a-z]+")) {
            throw new IllegalArgumentException("Expected IANA tzdb; got " + version);
        }
        out.printf(Locale.ROOT, "pub const TZDB_VERSION: &str = \"%s\";%n", version);
        var byRules = new LinkedHashMap<ZoneRules, Integer>();
        out.println("static ZONES: &[(&str, usize)] = &[");
        for (String id : new TreeSet<>(ZoneId.getAvailableZoneIds())) {
            if (!id.matches("[A-Za-z][A-Za-z0-9~/._+-]+")) {
                throw new IllegalArgumentException("Invalid region ID: " + id);
            }
            int index = byRules.computeIfAbsent(ZoneId.of(id).getRules(), unused -> byRules.size());
            out.printf(Locale.ROOT, "    (\"%s\", %d),%n", id, index);
        }
        out.println("];\nstatic RULES: &[ZoneRules] = &[");
        for (var rules : byRules.keySet()) {
            var historical = rules.getTransitions();
            int initial = (historical.isEmpty()
                    ? rules.getOffset(Instant.EPOCH) : historical.get(0).getOffsetBefore()).getTotalSeconds();
            out.printf(Locale.ROOT, "    ZoneRules { initial: %d, historical: &[%n", initial);
            for (var transition : historical) {
                out.printf(Locale.ROOT, "        (%d, %d),%n",
                        transition.toEpochSecond(), transition.getOffsetAfter().getTotalSeconds());
            }
            out.println("    ], recurring: &[");
            for (var rule : rules.getTransitionRules()) {
                int adjustment = switch (rule.getTimeDefinition()) {
                    case UTC -> 0;
                    case STANDARD -> rule.getStandardOffset().getTotalSeconds();
                    case WALL -> rule.getOffsetBefore().getTotalSeconds();
                };
                out.printf(Locale.ROOT,
                        "        Rule { month: %d, day: %d, weekday: %d, second: %d, before: %d, after: %d, adjustment: %d },%n",
                        rule.getMonth().getValue(), rule.getDayOfMonthIndicator(),
                        rule.getDayOfWeek() == null ? 0 : rule.getDayOfWeek().getValue(),
                        rule.isMidnightEndOfDay() ? 86400 : rule.getLocalTime().toSecondOfDay(),
                        rule.getOffsetBefore().getTotalSeconds(), rule.getOffsetAfter().getTotalSeconds(), adjustment);
            }
            out.println("    ] },");
        }
        out.println("];");
    }
}
