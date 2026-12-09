package oracle;

public class BootLib {
    public static int assetSize() { return run(); }

    public static int run() {
        try (var input = BootLib.class.getResourceAsStream("/META-INF/resources/webjars/oracle/asset.bin")) {
            if (input == null) throw new AssertionError("missing asset");
            return input.readAllBytes().length;
        } catch (java.io.IOException error) {
            throw new java.io.UncheckedIOException(error);
        }
    }
}

class Hidden { }
