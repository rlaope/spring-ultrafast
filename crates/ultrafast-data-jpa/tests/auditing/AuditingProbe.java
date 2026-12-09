package fixture;

import jakarta.persistence.*;
import java.time.Instant;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Configuration;
import org.springframework.data.annotation.CreatedDate;
import org.springframework.data.annotation.LastModifiedDate;
import org.springframework.data.jpa.domain.support.AuditingEntityListener;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.config.EnableJpaAuditing;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.web.bind.annotation.*;

@SpringBootApplication
public class AuditingProbe {
    public static void main(String[] args) {
        SpringApplication.run(AuditingProbe.class, args);
    }
}

@Configuration
@EnableJpaAuditing
class AuditConfiguration {}

@Entity
@Table(name = "audit_entries")
@EntityListeners(AuditingEntityListener.class)
class Entry {
    @Id @GeneratedValue(strategy = GenerationType.IDENTITY)
    Long id;
    String body;
    @CreatedDate @Column(name = "created_at") Instant createdAt;
    @LastModifiedDate @Column(name = "updated_at") Instant updatedAt;

    public Entry() {}
    String summary() {
        return body + ":" + createdAt.toString() + "|" + updatedAt.toString();
    }
}

interface Entries extends JpaRepository<Entry, Long> {}

@Service
class AuditService {
    private final Entries entries;
    AuditService(Entries entries) { this.entries = entries; }

    @Transactional
    public Entry changeManagedEntry() {
        Entry entry = entries.findById(1L).get();
        entry.body = "managed";
        return entry;
    }
}

@RestController
class AuditController {
    private final Entries entries;
    private final AuditService service;
    AuditController(Entries entries, AuditService service) {
        this.entries = entries;
        this.service = service;
    }

    @GetMapping("/managed")
    String managed() { return service.changeManagedEntry().summary(); }

    @GetMapping("/insert")
    String insert() {
        Entry entry = new Entry();
        entry.body = "original";
        return entries.save(entry).summary();
    }

    @GetMapping("/load")
    String load() { return entries.findById(1L).get().summary(); }

    @GetMapping("/noop")
    String noop() { return entries.save(entries.findById(1L).get()).summary(); }

    @GetMapping("/update")
    String update() {
        Entry entry = entries.findById(1L).get();
        entry.body = "changed";
        return entries.save(entry).summary();
    }
}
