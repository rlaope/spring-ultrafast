package example.minimvc;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.cache.annotation.EnableCaching;
import org.springframework.context.ConfigurableApplicationContext;

@SpringBootApplication(proxyBeanMethods = false)
@EnableCaching
@EnableConfigurationProperties(MiniSettings.class)
public class MiniMvc {
    public static void main(String[] args) {
        ConfigurableApplicationContext context = SpringApplication.run(MiniMvc.class, args);
        if (context == null) {
            throw new IllegalStateException("Expected the running application context");
        }
    }
}
