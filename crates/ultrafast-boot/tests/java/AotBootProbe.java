package bootgolden;

import java.util.List;
import org.springframework.aot.hint.ExecutableMode;
import org.springframework.aot.hint.RuntimeHints;
import org.springframework.aot.hint.RuntimeHintsRegistrar;
import org.springframework.aot.hint.TypeReference;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.ImportRuntimeHints;
import org.thymeleaf.expression.Numbers;
import org.thymeleaf.expression.Strings;
import org.thymeleaf.expression.Temporals;

@SpringBootApplication
@ImportRuntimeHints({AotBootProbe.Hints.class, AotBootProbe.Hints.class})
public class AotBootProbe {
    public static void main(String[] args) {
        SpringApplication.run(AotBootProbe.class, args);
        System.out.println("main");
    }

    public static class Hints implements RuntimeHintsRegistrar {
        @Override public void registerHints(RuntimeHints hints, ClassLoader loader) {
            hints.resources().registerPattern("probe/index.html");
            hints.reflection().registerType(AotBootProbe.class, type -> type.withJavaSerialization(true));
            hints.reflection().registerType(TypeReference.of(Numbers.class), type ->
                type.withMethod("sequence", List.of(TypeReference.of(Integer.class), TypeReference.of(Integer.class)), ExecutableMode.INVOKE));
            hints.reflection().registerType(TypeReference.of(Strings.class), type ->
                type.withMethod("listJoin", List.of(TypeReference.of(List.class), TypeReference.of(String.class)), ExecutableMode.INVOKE));
            hints.reflection().registerType(TypeReference.of(Temporals.class), type ->
                type.withMethod("format", List.of(TypeReference.of(java.time.temporal.Temporal.class), TypeReference.of(String.class)), ExecutableMode.INVOKE));
        }
    }
}
