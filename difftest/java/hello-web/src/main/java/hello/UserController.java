package hello;

import java.net.URI;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

import jakarta.validation.Valid;
import jakarta.validation.constraints.Email;
import jakarta.validation.constraints.Max;
import jakarta.validation.constraints.Min;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.Size;

import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestBody;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.bind.annotation.RestController;

@RestController
@RequestMapping("/users")
public class UserController {

	public record NewUser(@NotBlank @Size(max = 20) String name, @NotBlank @Email String email,
			@Min(0) @Max(150) int age) {
	}

	public record User(long id, String name, String email, int age) {
	}

	private final AtomicLong ids = new AtomicLong(1);

	private final Map<Long, User> users = new ConcurrentHashMap<>();

	public UserController() {
		this.users.put(1L, new User(1, "alice", "alice@example.com", 30));
	}

	/** JSON body with bean validation; 201 with a Location header. */
	@PostMapping
	public ResponseEntity<User> create(@Valid @RequestBody NewUser body) {
		long id = this.ids.incrementAndGet();
		User user = new User(id, body.name(), body.email(), body.age());
		this.users.put(id, user);
		return ResponseEntity.created(URI.create("/users/" + id)).body(user);
	}

	/** Path variable converted to a number; unknown ids go to the advice's handler (404). */
	@GetMapping("/{id}")
	public User get(@PathVariable long id) {
		User user = this.users.get(id);
		if (user == null) {
			throw new UserNotFoundException(id);
		}
		return user;
	}

}
