import java.net.URI;
import java.util.Optional;

import org.springframework.http.HttpStatus;
import org.springframework.http.ProblemDetail;
import org.springframework.http.ResponseEntity;
import org.springframework.test.web.servlet.setup.MockMvcBuilders;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RestController;
import tools.jackson.databind.json.JsonMapper;

import static org.springframework.test.web.servlet.request.MockMvcRequestBuilders.get;

class ResponseEntityOracle {
    @RestController
    static class Controller {
        @GetMapping("/wrapped")
        ResponseEntity<ProblemDetail> wrapped() {
            var problem = ProblemDetail.forStatusAndDetail(HttpStatus.BAD_REQUEST, "detail");
            problem.setInstance(URI.create("/provided"));
            return ResponseEntity.status(HttpStatus.CONFLICT).header("X-Test", "kept").body(problem);
        }

        @GetMapping("/some")
        ResponseEntity<String> some() {
            return ResponseEntity.of(Optional.of("Foo"));
        }

        @GetMapping("/none")
        ResponseEntity<String> none() {
            return ResponseEntity.of(Optional.empty());
        }
    }

    public static void main(String[] args) throws Exception {
        var mvc = MockMvcBuilders.standaloneSetup(new Controller()).build();
        var wrapped = mvc.perform(get("/wrapped")).andReturn().getResponse();
        var problem = JsonMapper.builder().build().readTree(wrapped.getContentAsString());
        System.out.println(wrapped.getStatus() + "|" + wrapped.getContentType() + "|"
                + wrapped.getHeader("X-Test") + "|" + problem.get("status").asInt() + "|"
                + problem.get("detail").asString() + "|" + problem.get("instance").asString());
        for (var path : new String[] {"/some", "/none"}) {
            var response = mvc.perform(get(path)).andReturn().getResponse();
            System.out.println(response.getStatus() + "|" + response.getContentAsString());
        }
    }
}
