package example.minimvc;

import org.springframework.data.domain.Page;
import org.springframework.http.HttpStatus;
import org.springframework.http.ResponseEntity;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.bind.annotation.RestController;

@RestController
public class EntriesApi {
    private final EntryService service;

    EntriesApi(EntryService service) { this.service = service; }

    @GetMapping("/api/entries/{id}")
    ResponseEntity<String> entry(@PathVariable("id") long id) {
        return ResponseEntity.of(java.util.Optional.of(service.label(id)));
    }

    @GetMapping("/api/find")
    String find(@RequestParam("prefix") String prefix, @RequestParam("page") int page,
                @RequestParam("size") int size) {
        Page<Entry> result = service.page(prefix, page, size);
        return result.getTotalElements() + ":" + result.getNumberOfElements();
    }

    @GetMapping("/api/cache/{id}")
    String cache(@PathVariable("id") long id) { return "load-" + service.countFor(id); }

    @PostMapping("/api/entries/{id}")
    @ResponseStatus(HttpStatus.CREATED)
    String store(@PathVariable("id") long id, @RequestParam("name") String name,
                 @RequestParam(value = "rollback", defaultValue = "false") boolean rollback) {
        service.store(id, name, rollback);
        return "stored";
    }
}
