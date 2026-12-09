package org.springframework.context.aot;

import bootgolden.AotBootProbe;
import org.springframework.aot.generate.ClassNameGenerator;
import org.springframework.aot.generate.DefaultGenerationContext;
import org.springframework.aot.generate.InMemoryGeneratedFiles;
import org.springframework.aot.hint.ResourcePatternHint;
import org.springframework.aot.hint.TypeReference;
import org.springframework.beans.factory.support.DefaultListableBeanFactory;
import org.springframework.beans.factory.support.RootBeanDefinition;
import org.springframework.javapoet.ClassName;

public class AotOracle {
    public static void main(String[] args) {
        var factory = new DefaultListableBeanFactory();
        factory.registerBeanDefinition("aotBootProbe", new RootBeanDefinition(AotBootProbe.class));
        var context = new DefaultGenerationContext(new ClassNameGenerator(ClassName.get("bootgolden", "Generated")), new InMemoryGeneratedFiles());
        new RuntimeHintsBeanFactoryInitializationAotProcessor().processAheadOfTime(factory).applyTo(context, null);
        var hints = context.getRuntimeHints();
        hints.resources().resourcePatternHints().forEach(group -> {
            var paths = group.getIncludes().stream().map(ResourcePatternHint::getPattern).sorted().toList();
            if (paths.contains("probe/index.html")) System.out.println("resources\t" + String.join(",", paths));
        });
        hints.reflection().typeHints().forEach(hint -> {
            String name = hint.getType().getName();
            if (!name.equals("bootgolden.AotBootProbe") && !name.startsWith("org.thymeleaf.expression.")) return;
            System.out.println("type\t" + name + "\t" + hint.hasJavaSerialization());
            hint.methods().forEach(method -> System.out.println("method\t" + name + "\t" + method.getName() + "\t"
                + String.join(",", method.getParameterTypes().stream().map(TypeReference::getName).toList()) + "\t" + method.getMode()));
        });
    }
}
