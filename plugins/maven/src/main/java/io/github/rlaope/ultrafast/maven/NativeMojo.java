package io.github.rlaope.ultrafast.maven;

import java.io.File;
import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.List;
import java.util.Locale;
import org.apache.commons.compress.archivers.zip.ZipArchiveEntry;
import org.apache.commons.compress.archivers.zip.ZipArchiveOutputStream;
import org.apache.maven.plugin.AbstractMojo;
import org.apache.maven.plugin.MojoExecutionException;
import org.apache.maven.plugins.annotations.Component;
import org.apache.maven.plugins.annotations.Parameter;
import org.apache.maven.project.MavenProject;
import org.apache.maven.project.MavenProjectHelper;

/** Shared native packaging for the package and Spring Boot-compatible goals. */
public abstract class NativeMojo extends AbstractMojo {
    private static final String CLASSIFIER = "ultrafast";
    private static final String PACKAGED = NativeMojo.class.getName() + ".packaged";

    @Parameter(defaultValue = "${project}", readonly = true, required = true)
    protected MavenProject project;

    @Parameter(defaultValue = "${plugin.version}", readonly = true, required = true)
    private String pluginVersion;

    @Parameter(property = "ultrafast.executable")
    private String executable;

    @Parameter(property = "ultrafast.mainClass")
    private String mainClass;

    @Component
    private MavenProjectHelper projectHelper;

    @Override
    public final void execute() throws MojoExecutionException {
        try {
            recordBuildInfo();
            if (Boolean.TRUE.equals(getPluginContext().get(PACKAGED))) {
                return;
            }
            Path root = project.getBasedir().toPath().toAbsolutePath();
            Path target = Path.of(project.getBuild().getDirectory()).toAbsolutePath();
            Files.createDirectories(target);
            boolean windows = System.getProperty("os.name").toLowerCase(Locale.ROOT).startsWith("windows");
            String binaryName = project.getArtifactId() + (windows ? ".exe" : "");
            Path binary = target.resolve(binaryName);
            Path archive = target.resolve(project.getBuild().getFinalName() + "-" + CLASSIFIER + ".zip");
            Files.deleteIfExists(binary);
            Files.deleteIfExists(archive);
            Path work = Files.createDirectories(target.resolve("ultrafast"));
            // Maven provides the resolved reactor model. Never re-enter Maven from its plugin.
            Path ownClasses = Path.of(project.getBuild().getOutputDirectory()).toAbsolutePath();
            List<String> runtime = project.getRuntimeClasspathElements().stream()
                    .filter(entry -> !Path.of(entry).toAbsolutePath().equals(ownClasses)).toList();
            if (project.getCompileClasspathElements().stream()
                    .anyMatch(entry -> !Path.of(entry).toAbsolutePath().equals(ownClasses) && !runtime.contains(entry))) {
                throw new MojoExecutionException("The current Ultrafast CLI cannot pass separate compile and runtime "
                        + "classpaths to native packaging; a provided or system dependency requires separate classpaths");
            }
            Path invocation = Files.createTempDirectory(work, "maven-");
            try {
                Path classpath = invocation.resolve("classpath.txt");
                Files.writeString(classpath, String.join(File.pathSeparator, runtime));
                String javaRelease = project.getProperties().getProperty("maven.compiler.release",
                        project.getProperties().getProperty("java.version", "17"));
                List<String> command = new ArrayList<>(List.of(cli(work, windows), "build", "--java", root.toString(),
                        "--out", invocation.resolve("gen").toString(), "--classpath", classpath.toString(),
                        "--java-release", javaRelease));
                if (mainClass != null && !mainClass.isBlank()) {
                    command.addAll(List.of("--main-class", mainClass));
                }
                Path output = invocation.resolve("cli.out");
                ProcessBuilder builder = new ProcessBuilder(command).directory(root.toFile());
                builder.environment().putIfAbsent("JAVA_HOME", System.getProperty("java.home"));
                builder.redirectError(ProcessBuilder.Redirect.INHERIT).redirectOutput(output.toFile());
                checked(builder, "ultrafast build");
                List<String> lines = Files.readAllLines(output);
                if (lines.size() != 1 || lines.get(0).isBlank()) {
                    throw new MojoExecutionException("ultrafast build did not report exactly one executable path");
                }
                Path nativeOutput = root.resolve(lines.get(0));
                if (!Files.isRegularFile(nativeOutput) || !Files.isExecutable(nativeOutput)) {
                    throw new MojoExecutionException("ultrafast build reported a missing or non-executable file: "
                            + nativeOutput);
                }
                packageBinary(nativeOutput, binary, archive);
            } finally {
                deleteInvocation(invocation);
            }
            projectHelper.attachArtifact(project, "zip", CLASSIFIER, archive.toFile());
            getPluginContext().put(PACKAGED, Boolean.TRUE);
            getLog().info("Native application: " + binary);
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
            throw new MojoExecutionException("Native packaging interrupted", e);
        } catch (IOException | org.apache.maven.artifact.DependencyResolutionRequiredException e) {
            throw new MojoExecutionException("Cannot package the native application", e);
        }
    }

    protected void recordBuildInfo() throws IOException {
        // Only the build-info goal writes Maven's build metadata.
    }

    private String cli(Path work, boolean windows) throws IOException, InterruptedException, MojoExecutionException {
        String override = executable != null ? executable : System.getenv("ULTRAFAST");
        if (override != null && !override.isBlank()) {
            return project.getBasedir().toPath().resolve(override).toAbsolutePath().toString();
        }
        String name = windows ? "ultrafast.exe" : "ultrafast";
        String path = System.getenv("PATH");
        if (path != null) {
            for (String dir : path.split(java.util.regex.Pattern.quote(File.pathSeparator))) {
                Path candidate = Path.of(dir).toAbsolutePath().resolve(name);
                if (!dir.isEmpty() && Files.isRegularFile(candidate) && Files.isExecutable(candidate)) {
                    return candidate.toString();
                }
            }
        }
        Path install = work.resolve("tool-" + pluginVersion);
        Path binary = install.resolve("bin").resolve(name);
        if (!Files.isExecutable(binary)) {
            ProcessBuilder cargo = new ProcessBuilder("cargo", "install", "ultrafast-cli", "--version",
                    "=" + pluginVersion, "--locked", "--root", install.toString());
            cargo.environment().put("ULTRAFAST_RELEASE_REGISTRY", "1");
            checked(cargo.inheritIO(), "install ultrafast-cli " + pluginVersion + " from crates.io");
        }
        if (!Files.isExecutable(binary)) {
            throw new MojoExecutionException("Installed Ultrafast CLI not executable: " + binary);
        }
        return binary.toString();
    }

    private static void packageBinary(Path source, Path binary, Path archive) throws IOException {
        Files.copy(source, binary, StandardCopyOption.COPY_ATTRIBUTES);
        try (ZipArchiveOutputStream zip = new ZipArchiveOutputStream(archive)) {
            ZipArchiveEntry entry = new ZipArchiveEntry(binary.getFileName().toString());
            entry.setUnixMode(0100755);
            zip.putArchiveEntry(entry);
            Files.copy(binary, zip);
            zip.closeArchiveEntry();
        } catch (IOException e) {
            Files.deleteIfExists(archive);
            Files.deleteIfExists(binary);
            throw e;
        }
    }

    private static void deleteInvocation(Path invocation) throws IOException {
        try (var paths = Files.walk(invocation)) {
            for (Path path : paths.sorted(Comparator.reverseOrder()).toList()) {
                Files.delete(path);
            }
        }
    }

    private static void checked(ProcessBuilder builder, String operation)
            throws IOException, InterruptedException, MojoExecutionException {
        Process process = builder.start();
        try {
            int status = process.waitFor();
            if (status != 0) {
                throw new MojoExecutionException(operation + " exited with status " + status);
            }
        } catch (InterruptedException e) {
            process.destroy();
            throw e;
        }
    }
}
