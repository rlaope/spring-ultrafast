import java.util.List;
import org.springframework.aot.hint.ExecutableMode;
import org.springframework.aot.hint.RuntimeHints;
import org.springframework.aot.hint.RuntimeHintsRegistrar;
import org.springframework.aot.hint.TypeReference;

public class SpringHintsProbe implements RuntimeHintsRegistrar {
    static class Nested {}
    static int callbacks;

    @Override
    public void registerHints(RuntimeHints hints, ClassLoader loader) {
        var reflection = hints.reflection();
        var resources = hints.resources();
        System.out.println(resources.registerPattern("db/postgres/*.sql") == resources);
        System.out.println(resources.registerPattern("messages/*") == hints.resources());
        System.out.println(reflection.registerType(Nested.class, b -> {
            callbacks++;
            b.withJavaSerialization(true);
        }) == reflection);
        System.out.println(reflection.registerType(TypeReference.of(Nested.class), b -> {
            callbacks++;
            b.withMethod("format", List.of(TypeReference.of(String.class), TypeReference.of(int.class)), ExecutableMode.INVOKE);
        }) == hints.reflection());
    }

    public static void main(String[] args) {
        var hints = new RuntimeHints();
        new SpringHintsProbe().registerHints(hints, null);
        var reflection = hints.reflection();
        System.out.println(callbacks);
        var type = reflection.getTypeHint(Nested.class);
        System.out.println((Object) type);
        System.out.println(type.hasJavaSerialization());
        var match = type.methods().findFirst().get();
        System.out.println(match.getName());
        System.out.println(match.getMode() == ExecutableMode.INVOKE);
        reflection.registerType(Nested.class, b -> {
            b.withJavaSerialization(false);
            b.withMethod("format", List.of(TypeReference.of(String.class), TypeReference.of(int.class)), ExecutableMode.INVOKE);
            b.withMethod("format", List.of(TypeReference.of(int.class), TypeReference.of(String.class)), ExecutableMode.INVOKE);
        });
        var updated = reflection.getTypeHint(Nested.class);
        System.out.println(updated.hasJavaSerialization());
        System.out.println(type.hasJavaSerialization());
        System.out.println(updated.methods().toList().size());
        System.out.println(hints.resources().resourcePatternHints().findFirst().get().getIncludes().get(2).getPattern());
        try { hints.resources().registerPattern("/absolute"); }
        catch (IllegalArgumentException error) { System.out.println(error.getMessage()); }
        RuntimeException expected = new RuntimeException("callback");
        try { reflection.registerType(SpringHintsProbe.class, b -> { throw expected; }); }
        catch (RuntimeException actual) { System.out.println(actual == expected); }
        System.out.println(reflection.getTypeHint(SpringHintsProbe.class).hasJavaSerialization());
        System.out.println(new RuntimeHints().reflection().getTypeHint(Nested.class) == null);
    }
}
