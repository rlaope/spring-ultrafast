package io.github.rlaope.ultrafast.gradle;

import java.util.Locale;
import org.gradle.api.Plugin;
import org.gradle.api.Project;
import org.gradle.api.plugins.BasePlugin;
import org.gradle.api.tasks.compile.JavaCompile;

/** Builds a native executable in place of the Spring Boot executable jar. */
public final class UltrafastPlugin implements Plugin<Project> {
    private static final String BOOT_VERSION = "4.1.2";

    @Override
    public void apply(Project project) {
        project.getPluginManager().apply("java");
        var providers = project.getProviders();
        var bootVersion = providers.gradleProperty("ultrafast.bootVersion").orElse(BOOT_VERSION);
        var dependencies = project.getDependencies();
        // Spring Boot's plugin would import this BOM when dependency-management is present.
        dependencies.add("implementation", dependencies.platform(
                "org.springframework.boot:spring-boot-dependencies:" + bootVersion.get()));

        var compile = project.getTasks().named("compileJava", JavaCompile.class);
        var windows = System.getProperty("os.name").toLowerCase(Locale.ROOT).startsWith("windows");
        var artifact = project.getName() + (windows ? ".exe" : "");
        var nativeTask = project.getTasks().register("bootJar", NativeTask.class, task -> {
            task.setGroup(BasePlugin.BUILD_GROUP);
            task.setDescription("Translate the Java application and package a native executable");
            task.getProjectDirectory().set(project.getLayout().getProjectDirectory());
            task.getWorkDirectory().set(project.getLayout().getBuildDirectory().dir("ultrafast"));
            task.getBinary().set(project.getLayout().getBuildDirectory().file("native/" + artifact));
            task.getCompileClasspath().from(project.getConfigurations().getByName("compileClasspath"));
            task.getRuntimeClasspath().from(project.getConfigurations().getByName("runtimeClasspath"));
            task.getJavaRelease().set(compile.flatMap(t -> t.getOptions().getRelease()).map(Object::toString)
                    .orElse(compile.map(t -> t.getSourceCompatibility().replaceFirst("^1[.]", ""))));
            task.getJavaHome().set(compile.flatMap(JavaCompile::getJavaCompiler)
                    .map(compiler -> compiler.getMetadata().getInstallationPath().getAsFile().getAbsolutePath()));
            task.getExecutable().set(providers.gradleProperty("ultrafast.executable")
                    .orElse(providers.environmentVariable("ULTRAFAST"))
                    .orElse(windows ? "ultrafast.exe" : "ultrafast"));
            task.getMainClass().set(providers.gradleProperty("ultrafast.mainClass"));
            // The external CLI, Rust toolchain and registry may change independently of Gradle.
            task.getOutputs().upToDateWhen(ignored -> false);
        });
        project.getTasks().named(BasePlugin.ASSEMBLE_TASK_NAME).configure(task -> task.dependsOn(nativeTask));
    }
}
