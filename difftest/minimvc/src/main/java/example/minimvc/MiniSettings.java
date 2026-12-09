package example.minimvc;

import org.springframework.boot.context.properties.ConfigurationProperties;

@ConfigurationProperties("mini")
public record MiniSettings(String label) {}
