package hello;

import java.util.LinkedHashMap;
import java.util.Map;

import org.springframework.web.bind.annotation.CookieValue;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RequestHeader;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

@RestController
public class HelloController {

	/** Query parameter with a default value, plain text response. */
	@GetMapping("/hello")
	public String hello(@RequestParam(defaultValue = "World") String name) {
		return "Hello, " + name + "!";
	}

	/** Path variable, JSON response. */
	@GetMapping("/greet/{name}")
	public Map<String, Object> greet(@PathVariable String name) {
		Map<String, Object> body = new LinkedHashMap<>();
		body.put("greeting", "Hello, " + name + "!");
		body.put("length", name.length());
		return body;
	}

	/** Required, converted query parameters. */
	@GetMapping("/add")
	public Map<String, Object> add(@RequestParam int a, @RequestParam int b) {
		Map<String, Object> body = new LinkedHashMap<>();
		body.put("a", a);
		body.put("b", b);
		body.put("sum", a + b);
		return body;
	}

	/** Request header echo (required header plus one with a default). */
	@GetMapping("/echo/headers")
	public Map<String, Object> echoHeaders(@RequestHeader("X-Request-Id") String requestId,
			@RequestHeader(value = "Accept-Language", defaultValue = "en") String language) {
		Map<String, Object> body = new LinkedHashMap<>();
		body.put("requestId", requestId);
		body.put("language", language);
		return body;
	}

	/** Cookie value with a default. */
	@GetMapping("/cookie")
	public Map<String, Object> cookie(@CookieValue(value = "session", defaultValue = "none") String session) {
		Map<String, Object> body = new LinkedHashMap<>();
		body.put("session", session);
		return body;
	}

	/** Handled by the advice's IllegalStateException handler. */
	@GetMapping("/boom")
	public String boom() {
		throw new IllegalStateException("the boom endpoint always fails");
	}

}
