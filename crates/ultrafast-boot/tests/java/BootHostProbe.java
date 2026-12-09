package bootgolden;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.ConfigurableApplicationContext;

@SpringBootApplication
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
    }
}
