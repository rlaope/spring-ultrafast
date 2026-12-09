package fixture;

import jakarta.persistence.*;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;
import org.springframework.web.bind.annotation.*;

@SpringBootApplication
public class EmbeddedProbe {
    public static void main(String[] args) {
        SpringApplication.run(EmbeddedProbe.class, args);
    }
}

@Entity
@Table(name = "embedded_entries")
class Entry {
    @Id @GeneratedValue(strategy = GenerationType.IDENTITY)
    Long id;
    @Embedded Contents contents;
    @Embedded Label secondary;
    @Transient boolean modifiedInMemory;

    public Entry() {}
    String summary() {
        return contents.title.slug + ":" + contents.body + ":" + (secondary == null)
                + ":" + modifiedInMemory;
    }
}

@Embeddable
class Contents {
    @Embedded Title title;
    @Column(nullable = false) String body;
    public Contents() {}
}

@Embeddable
class Title {
    @Column(nullable = false) String slug;
    public Title() {}
}

@Embeddable
class Label {
    @Column(name = "secondary_label") String name;
    public Label() {}
}

interface Entries extends JpaRepository<Entry, Long> {
    @Query("select e.contents.title.slug from Entry e where e.id = ?1")
    String slug(long id);
}

@RestController
class EmbeddedController {
    private final Entries entries;
    EmbeddedController(Entries entries) { this.entries = entries; }

    @GetMapping("/insert")
    String insert() {
        Entry entry = new Entry();
        entry.contents = new Contents();
        entry.contents.title = new Title();
        entry.contents.title.slug = "flat-slug";
        entry.contents.body = "original";
        entry.modifiedInMemory = true;
        return entries.save(entry).summary();
    }

    @GetMapping("/slug")
    String slug() { return entries.slug(1L); }

    @GetMapping("/load")
    String load() { return entries.findById(1L).get().summary(); }

    @GetMapping("/update")
    String update() {
        Entry entry = entries.findById(1L).get();
        entry.contents.body = "changed";
        entry.secondary = new Label();
        entry.secondary.name = "subtitle";
        return entries.save(entry).summary();
    }
}
