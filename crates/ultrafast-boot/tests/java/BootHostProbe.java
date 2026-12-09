package bootgolden;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.ConfigurableApplicationContext;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.stereotype.Component;
import org.springframework.stereotype.Service;

@SpringBootApplication(proxyBeanMethods = false)
@EnableConfigurationProperties(ProbeSettings.class)
public class BootHostProbe {
    static int constructed;

    public BootHostProbe() {
        constructed++;
    }

    public static void main(String[] args) {
        System.out.println("before=" + constructed);
        ConfigurableApplicationContext first = SpringApplication.run(BootHostProbe.class, args);
        ConfigurableApplicationContext second = SpringApplication.run(BootHostProbe.class, args);
        System.out.println("constructed=" + constructed);
        System.out.println("nonNull=" + (first != null && second != null));
        System.out.println("distinct=" + (first != second));
        System.out.println("bean=" + ProbeComponent.value);
        System.out.println("component-count=" + ProbeComponent.constructed);
        Object a = first.getBean("probeComponent");
        Object b = second.getBean("probeComponent");
        System.out.println("singleton=" + (a == first.getBean("probeComponent")));
        System.out.println("contextIdentity=" + (a != b));
    }
}

@ConfigurationProperties("probe")
record ProbeSettings(String label) {}

@Configuration(proxyBeanMethods = false)
class ProbeConfig {
    @Bean
    String label(@Value("${probe.prefix}") String prefix, ProbeSettings settings) {
        return prefix + settings.label();
    }
}

@Service
class ProbeService {
    final String label;
    ProbeService(String label) { this.label = label; }
}

@Component
class ProbeComponent {
    static String value;
    static int constructed;

    ProbeComponent(ProbeService service) {
        value = service.label;
        constructed++;
    }
}
