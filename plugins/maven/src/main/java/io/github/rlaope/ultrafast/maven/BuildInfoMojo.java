package io.github.rlaope.ultrafast.maven;

import java.io.IOException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Map;
import java.util.Properties;
import org.apache.maven.plugins.annotations.LifecyclePhase;
import org.apache.maven.plugins.annotations.Mojo;
import org.apache.maven.plugins.annotations.Parameter;
import org.apache.maven.plugins.annotations.ResolutionScope;

/** Preserves build-info and uses that existing execution to package unchanged PetClinic. */
@Mojo(name = "build-info", defaultPhase = LifecyclePhase.PREPARE_PACKAGE, requiresDependencyResolution = ResolutionScope.COMPILE_PLUS_RUNTIME)
public final class BuildInfoMojo extends NativeMojo {
    @Parameter
    private Map<String, String> additionalProperties;

    @Override
    protected void recordBuildInfo() throws IOException {
        Properties properties = new Properties();
        properties.setProperty("build.group", project.getGroupId());
        properties.setProperty("build.artifact", project.getArtifactId());
        properties.setProperty("build.name", project.getName());
        properties.setProperty("build.version", project.getVersion());
        if (additionalProperties != null) {
            additionalProperties.forEach((key, value) -> properties.setProperty("build." + key, value));
        }
        Path out = Path.of(project.getBuild().getOutputDirectory()).resolve("META-INF/build-info.properties");
        Files.createDirectories(out.getParent());
        try (var writer = Files.newBufferedWriter(out)) {
            properties.store(writer, null);
        }
    }
}
