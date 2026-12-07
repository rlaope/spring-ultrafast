package hello;

import java.util.LinkedHashMap;
import java.util.Map;

import org.springframework.http.HttpStatus;
import org.springframework.http.ProblemDetail;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.RestControllerAdvice;

@RestControllerAdvice
public class GlobalExceptionHandler {

	/** Custom exception -> RFC 9457 problem detail. */
	@ExceptionHandler(UserNotFoundException.class)
	public ProblemDetail userNotFound(UserNotFoundException ex) {
		ProblemDetail pd = ProblemDetail.forStatusAndDetail(HttpStatus.NOT_FOUND, ex.getMessage());
		pd.setTitle("User not found");
		pd.setProperty("userId", ex.getId());
		return pd;
	}

	/** Custom exception -> custom JSON body and status. */
	@ExceptionHandler(IllegalStateException.class)
	public ResponseEntity<Map<String, Object>> conflict(IllegalStateException ex) {
		Map<String, Object> body = new LinkedHashMap<>();
		body.put("error", "conflict");
		body.put("message", ex.getMessage());
		return ResponseEntity.status(HttpStatus.CONFLICT).body(body);
	}

}
