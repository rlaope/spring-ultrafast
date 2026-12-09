package mvcprobe;

import com.fasterxml.jackson.annotation.JsonTypeInfo;
import com.fasterxml.jackson.annotation.JsonTypeName;
import jakarta.validation.Valid;
import jakarta.validation.constraints.Email;
import jakarta.validation.constraints.NotBlank;
import java.util.NoSuchElementException;
import java.util.Optional;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.data.domain.Pageable;
import org.springframework.data.web.config.PageableHandlerMethodArgumentResolverCustomizer;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.MethodArgumentNotValidException;
import org.springframework.web.bind.annotation.*;
import tools.jackson.databind.ObjectMapper;

import static com.fasterxml.jackson.annotation.JsonTypeInfo.As.WRAPPER_OBJECT;
import static com.fasterxml.jackson.annotation.JsonTypeInfo.Id.NAME;
import static org.springframework.http.HttpStatus.BAD_REQUEST;
import static org.springframework.http.HttpStatus.NO_CONTENT;
import static org.springframework.http.HttpStatus.NOT_FOUND;

@SpringBootApplication
public class Probe {
    public static void main(String[] args) {
        SpringApplication.run(Probe.class, args);
    }
}

interface Reader {
    Input read(String json);
}

interface Marker {
    String marker();
}

class Codec implements Reader, Marker {
    private final ObjectMapper mapper;

    Codec(ObjectMapper mapper) { this.mapper = mapper; }

    public Input read(String json) { return mapper.readValue(json, Input.class); }
    public String marker() { return "codec"; }
}

@Configuration
class Factories {
    @Bean
    Codec codec(ObjectMapper mapper) { return new Codec(mapper); }

    @Bean
    PageableHandlerMethodArgumentResolverCustomizer customizer() {
        return resolver -> {
            resolver.setPageParameterName("offset");
            resolver.setSizeParameterName("limit");
        };
    }
}

@JsonTypeName("item")
@JsonTypeInfo(include = WRAPPER_OBJECT, use = NAME)
record Input(@NotBlank String label, @Email String email) {}

@JsonTypeName("item")
@JsonTypeInfo(include = WRAPPER_OBJECT, use = NAME)
record Output(String label, String email) {}

class Name {
    final String value;
    public Name(String value) { this.value = value; }
}

@RestController
class Endpoints {
    private final Reader reader;
    private final Marker marker;

    Endpoints(Reader reader, Marker marker) {
        this.reader = reader;
        this.marker = marker;
    }

    @GetMapping("/mapper")
    public Output mapper() {
        Input data = reader.read("{\"item\":{\"label\":\"from JSON\",\"email\":null}}");
        return new Output(data.label(), reader == (Object) marker ? marker.marker() : "different object");
    }

    @GetMapping("/items")
    public String items(Pageable pageable) {
        return pageable.getPageNumber() + ":" + pageable.getPageSize();
    }

    @GetMapping(value = "/items", params = {"name"})
    public String named(@RequestParam Name name, Pageable pageable) {
        return name.value + ":" + items(pageable);
    }

    @PutMapping("/items/{name}")
    public ResponseEntity<Output> put(@PathVariable Name name, @Valid @RequestBody Input input) {
        return ResponseEntity.of(Optional.of(new Output(name.value + ":" + input.label(), input.email())));
    }

    @DeleteMapping("/items/{name}")
    @ResponseStatus(NO_CONTENT)
    public void delete(@PathVariable Name name) {
        if (name.value.equals("missing")) throw new NoSuchElementException();
    }

    @DeleteMapping("/implicit-status")
    public void deleteWithoutResponseStatus() {}

    @ExceptionHandler(NoSuchElementException.class)
    @ResponseStatus(NOT_FOUND)
    void missing() {}
}

@RestController
class ValidatedEndpoint {
    @PutMapping("/validated")
    public String put(@Valid @RequestBody Input input) { return input.label(); }

    @ExceptionHandler(MethodArgumentNotValidException.class)
    @ResponseStatus(BAD_REQUEST)
    @ResponseBody
    String invalid(MethodArgumentNotValidException error) {
        var field = error.getFieldError();
        return field.getField() + ":" + field.getDefaultMessage();
    }
}
