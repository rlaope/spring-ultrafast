package servletprobe;

import org.springframework.beans.factory.annotation.Value;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.ConfigurableApplicationContext;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RestController;

@SpringBootApplication(proxyBeanMethods = false)
public class ServletProbe {
    static int after;
    static Echo bean;

    public static void main(String[] args) {
        ConfigurableApplicationContext context = SpringApplication.run(ServletProbe.class, args);
        bean = (Echo) context.getBean("echo");
        after = 9;
    }
}

@RestController
class Echo {
    private final String greeting;
    private int requests;

    Echo(@Value("${probe.greeting}") String greeting) { this.greeting = greeting; }

    @GetMapping(value = {"/echo", "/alias"}, produces = "text/plain")
    String echo() {
        if (ServletProbe.bean != this) throw new IllegalStateException();
        return greeting + ":" + (ServletProbe.after + ++requests);
    }
}
