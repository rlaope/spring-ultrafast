package hello;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;

/** The Java side of the hello-web differential test (see examples/hello-web for the Rust side). */
@SpringBootApplication
public class HelloWebApplication {

	public static void main(String[] args) {
		SpringApplication.run(HelloWebApplication.class, args);
	}

}
