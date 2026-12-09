package actuatorprobe;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.cache.annotation.Cacheable;
import org.springframework.cache.annotation.EnableCaching;
import org.springframework.stereotype.Service;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RestController;

@SpringBootApplication
@EnableCaching
public class ActuatorProbe {
    public static void main(String[] args) {
        SpringApplication.run(ActuatorProbe.class, args);
    }
}

@RestController
class HelloController {
    private final Counter counter;

    HelloController(Counter counter) { this.counter = counter; }

    @GetMapping("/hello")
    public String hello() {
        return "from the translated controller";
    }

    @GetMapping("/count/{key}")
    public String count(@PathVariable long key) { return "loads=" + counter.load(key); }
}

@Service
class Counter {
    private int loads;

    @Cacheable("counts")
    public int load(long key) { return ++loads; }
}
