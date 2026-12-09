package io.github.rlaope.ultrafast.gradle;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.List;
import javax.inject.Inject;
import org.gradle.api.DefaultTask;
import org.gradle.api.GradleException;
import org.gradle.api.file.ConfigurableFileCollection;
import org.gradle.api.file.DirectoryProperty;
import org.gradle.api.file.FileSystemOperations;
import org.gradle.api.file.RegularFileProperty;
import org.gradle.api.provider.Property;
import org.gradle.api.tasks.Classpath;
import org.gradle.api.tasks.Input;
import org.gradle.api.tasks.Internal;
import org.gradle.api.tasks.Optional;
import org.gradle.api.tasks.OutputFile;
import org.gradle.api.tasks.TaskAction;
import org.gradle.work.DisableCachingByDefault;

@DisableCachingByDefault(because = "Ultrafast uses external Rust toolchains and adapter sources")
public abstract class NativeTask extends DefaultTask {
    @Inject protected abstract FileSystemOperations getFileSystemOperations();

    @Internal public abstract DirectoryProperty getProjectDirectory();
    @Internal public abstract DirectoryProperty getWorkDirectory();
    @OutputFile public abstract RegularFileProperty getBinary();
    @Classpath public abstract ConfigurableFileCollection getCompileClasspath();
    @Classpath public abstract ConfigurableFileCollection getRuntimeClasspath();
    @Input public abstract Property<String> getJavaRelease();
    @Input public abstract Property<String> getJavaHome();
    @Input public abstract Property<String> getExecutable();
    @Input @Optional public abstract Property<String> getMainClass();

    private static Path writeClasspath(Path output, Iterable<File> entries) throws IOException {
        var paths = new ArrayList<String>();
        for (var entry : entries) {
            paths.add(entry.getAbsolutePath());
        }
        return Files.writeString(output, String.join(File.pathSeparator, paths));
    }

    @TaskAction
    public final void buildNative() throws IOException, InterruptedException {
        var root = getProjectDirectory().get().getAsFile().toPath();
        var binary = getBinary().get().getAsFile().toPath();
        Files.deleteIfExists(binary);
        var work = Files.createDirectories(getWorkDirectory().get().getAsFile().toPath());
        var generated = work.resolve("gen");
        // The CLI always creates a fresh generated workspace. Delete only its task-owned output.
        getFileSystemOperations().delete(spec -> spec.delete(generated.toFile()));
        var compile = writeClasspath(work.resolve("classpath.txt"), getCompileClasspath().getFiles());
        var runtime = writeClasspath(work.resolve("runtime-classpath.txt"), getRuntimeClasspath().getFiles());
        var stdout = work.resolve("cli.stdout");
        var stderr = work.resolve("cli.stderr");
        var args = new ArrayList<>(List.of(executable(root), "build", "--java", root.toString(),
                "--out", generated.toString(), "--classpath", compile.toString(),
                "--runtime-classpath", runtime.toString(), "--java-release", getJavaRelease().get()));
        if (getMainClass().isPresent()) {
            args.addAll(List.of("--main-class", getMainClass().get()));
        }
        var builder = new ProcessBuilder(args).directory(root.toFile())
                .redirectError(stderr.toFile()).redirectOutput(stdout.toFile());
        builder.environment().put("JAVA_HOME", getJavaHome().get());
        getLogger().lifecycle("Running ultrafast build for {}", root);
        Process process;
        try {
            process = builder.start();
        } catch (IOException e) {
            throw new GradleException("Cannot launch " + args.get(0)
                    + "; set ULTRAFAST or -Pultrafast.executable to an installed CLI", e);
        }
        try {
            int status = process.waitFor();
            String diagnostics = Files.readString(stderr).stripTrailing();
            if (!diagnostics.isBlank()) {
                // Inherited stderr goes to the Gradle daemon rather than the build client.
                if (status == 0) {
                    getLogger().warn(diagnostics);
                } else {
                    getLogger().error(diagnostics);
                }
            }
            if (status != 0) {
                throw new GradleException("ultrafast build exited with status " + status);
            }
        } catch (InterruptedException e) {
            process.destroy();
            Thread.currentThread().interrupt();
            throw e;
        }
        var lines = Files.readAllLines(stdout);
        if (lines.size() != 1 || lines.get(0).isBlank()) {
            throw new GradleException("ultrafast build did not report exactly one executable path: " + stdout);
        }
        var source = root.resolve(lines.get(0));
        if (!Files.isRegularFile(source) || !Files.isExecutable(source)) {
            throw new GradleException("ultrafast build reported a missing or non-executable file: " + source);
        }
        Files.createDirectories(binary.getParent());
        Files.copy(source, binary, StandardCopyOption.COPY_ATTRIBUTES);
        getLogger().lifecycle("Native application: {}", binary);
    }

    private String executable(Path root) {
        String chosen = getExecutable().get();
        // A bare command uses PATH; a path is relative to the app, not the Gradle daemon.
        Path value = Path.of(chosen);
        return value.getParent() != null ? root.resolve(value).toString() : chosen;
    }
}
