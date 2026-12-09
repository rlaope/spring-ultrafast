import org.springframework.data.domain.Pageable;
import org.springframework.data.web.config.PageableHandlerMethodArgumentResolverCustomizer;
import org.springframework.web.bind.annotation.DeleteMapping;
import org.springframework.web.bind.annotation.PutMapping;
import org.springframework.web.bind.annotation.RequestBody;

public class RequestProbe {
    private String note = "original";

    public PageableHandlerMethodArgumentResolverCustomizer pageNames() {
        return resolver -> {
            resolver.setSizeParameterName("size-first");
            resolver.setPageParameterName("offset");
            resolver.setSizeParameterName("limit");
        };
    }

    @DeleteMapping("/snapshot/{key}")
    public String show() {
        return note;
    }

    @PutMapping("/notes/{key}")
    public String put(@RequestBody String body) {
        note = body;
        return note;
    }

    @DeleteMapping(path = "/notes/{key}")
    public String delete() {
        String removed = note;
        note = "deleted";
        return removed;
    }

    @PutMapping("/optional")
    public String optional(@RequestBody(required = false) String body) {
        return body == null ? "absent" : "present=" + body;
    }

    @PutMapping("/pages")
    public String pages(Pageable page) {
        return page.getPageNumber() + ":" + page.getPageSize() + ":" + page.getOffset();
    }

    public static void main(String[] args) {}
}
