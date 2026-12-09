package servletprobe;

import org.springframework.beans.factory.annotation.Value;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.ConfigurableApplicationContext;
import java.util.Optional;
import org.springframework.cache.annotation.EnableCaching;
import org.springframework.http.HttpStatus;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.ControllerAdvice;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseBody;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@SpringBootApplication(proxyBeanMethods = false)
@EnableCaching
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

    @GetMapping(value = "/item/{id}", produces = "text/plain")
    String item(@PathVariable("id") long id,
                @RequestParam(value = "limit", defaultValue = "10") int limit,
                @RequestParam(value = "brief", defaultValue = "false") boolean brief,
                @RequestParam(value = "tag", required = false) String tag) {
        return id + ":" + limit + ":" + brief + ":" + tag;
    }

    @GetMapping(value = "/query", produces = "text/plain")
    String query(@RequestParam("name") String name) { return name; }

    @GetMapping("/result/{id}")
    ResponseEntity<String> result(@PathVariable("id") long id) {
        if (id < 0) throw new MissingResult();
        return ResponseEntity.of(id == 0 ? Optional.empty() : Optional.of("found"));
    }

    @PostMapping("/result/{id}")
    @ResponseStatus(HttpStatus.CREATED)
    String create(@PathVariable("id") long id, @RequestParam("phrase") String phrase,
                  @RequestParam("source") String source) {
        return id + ":" + phrase + ":" + source;
    }
}

class MissingResult extends RuntimeException {}

@ControllerAdvice
class ResultAdvice {
    @ExceptionHandler(MissingResult.class)
    @ResponseBody
    @ResponseStatus(code = HttpStatus.NOT_FOUND)
    String missing(MissingResult error) { return error == null ? "unbound" : "not found"; }
}
