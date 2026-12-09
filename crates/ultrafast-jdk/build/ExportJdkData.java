// Export Unicode data from the same JDK that attributes the input sources.
// This build-time tool is not linked into an application or invoked at runtime.
import java.io.IOException;
import java.io.PrintWriter;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;

class ExportJdkData {
    public static void main(String[] args) throws IOException {
        try (var output = new PrintWriter(Files.newBufferedWriter(Path.of(args[0]), StandardCharsets.UTF_8))) {
            output.println("&[");
            for (int cp = 0; cp <= Character.MAX_CODE_POINT; cp++) {
                int folded = Character.toLowerCase(Character.toUpperCase(cp));
                if (folded != cp) {
                    output.printf("    (0x%x, 0x%x),%n", cp, folded);
                }
            }
            output.println("]");
            if (output.checkError()) {
                throw new IOException("Could not write JDK case data");
            }
        }
    }
}
