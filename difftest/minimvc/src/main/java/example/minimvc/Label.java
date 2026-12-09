package example.minimvc;

import org.springframework.beans.factory.annotation.Value;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;

@Configuration(proxyBeanMethods = false)
public class Label {
    @Bean
    String prefix(@Value("${mini.prefix}") String prefix, MiniSettings settings) {
        return prefix + settings.label();
    }
}
