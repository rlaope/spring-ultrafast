package hello;

public class UserNotFoundException extends RuntimeException {

	private final long id;

	public UserNotFoundException(long id) {
		super("User " + id + " does not exist");
		this.id = id;
	}

	public long getId() {
		return this.id;
	}

}
