package servletprobe;

import java.util.Collection;
import jakarta.persistence.Column;
import jakarta.persistence.Entity;
import jakarta.persistence.GeneratedValue;
import jakarta.persistence.GenerationType;
import jakarta.persistence.MappedSuperclass;
import jakarta.persistence.Id;
import jakarta.persistence.Table;
import org.springframework.cache.annotation.Cacheable;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.dao.DataAccessException;
import org.springframework.dao.DataIntegrityViolationException;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import org.springframework.data.domain.PageRequest;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;
import org.springframework.data.repository.Repository;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

@Entity
@Table(name = "catalog")
class CatalogItem {
    @Id private Long id;
    private String label;
    protected CatalogItem() {}
    CatalogItem(Long id, String label) { this.id = id; this.label = label; }
    public String getLabel() { return label; }
}

interface Catalog extends JpaRepository<CatalogItem, Long> {
    Page<CatalogItem> findByLabelStartingWith(String prefix, Pageable pageable);
    @Query("select c.label from CatalogItem c where c.id = ?1")
    String labelFor(long id);
}

@RestController
class RepositoryProbe {
    private final Catalog catalog;
    RepositoryProbe(Catalog catalog) { this.catalog = catalog; }

    @GetMapping("/repo/find/{id}")
    String find(@PathVariable("id") long id) {
        return catalog.findById(id).map(CatalogItem::getLabel).orElse("absent");
    }

    @GetMapping("/repo/label/{id}")
    String label(@PathVariable("id") long id) { return "label=" + catalog.labelFor(id); }

    @GetMapping("/repo/starts")
    String starts(@RequestParam("prefix") String prefix, @RequestParam("page") int page) {
        Page<CatalogItem> query = catalog.findByLabelStartingWith(prefix, PageRequest.of(page, 1));
        return query.getTotalElements() + ":" + query.getNumberOfElements();
    }

    @PostMapping("/repo/store/{id}")
    String store(@PathVariable("id") long id, @RequestParam("label") String label) {
        CatalogItem item = new CatalogItem(id, label);
        CatalogItem saved = catalog.save(item);
        return (saved != item) + ":" + saved.getLabel();
    }
}

@MappedSuperclass
class CodeIdentity {
    @Id @GeneratedValue(strategy = GenerationType.IDENTITY) private Integer id;
    public Integer getId() { return id; }
}

@MappedSuperclass
class CodeLabel extends CodeIdentity {
    @Column(name = "code_text", length = 30) private String displayName;
    public String getDisplayName() { return displayName; }
    public void setDisplayName(String displayName) { this.displayName = displayName; }
}

@Entity
@Table(name = "generated_codes")
class GeneratedCode extends CodeLabel {}

interface GeneratedCodes extends JpaRepository<GeneratedCode, Integer> {}

interface CodeSearch extends Repository<GeneratedCode, Integer> {
    @Transactional(readOnly = true)
    @Cacheable("codes")
    Collection<GeneratedCode> findAll();

    @Transactional(readOnly = true)
    @Cacheable("codes")
    Page<GeneratedCode> findAll(Pageable pageable);

    Page<GeneratedCode> findByDisplayNameStartingWith(String displayName, Pageable pageable);
}

@RestController
class GeneratedCodeProbe {
    private final GeneratedCodes codes;
    private final CodeSearch search;

    GeneratedCodeProbe(GeneratedCodes codes, CodeSearch search) {
        this.codes = codes;
        this.search = search;
    }

    @PostMapping("/codes")
    String insert(@RequestParam String name) {
        GeneratedCode code = new GeneratedCode();
        code.setDisplayName(name);
        GeneratedCode saved = codes.saveAndFlush(code);
        return (code == saved) + ":" + code.getId() + ":" + saved.getDisplayName();
    }

    @PostMapping("/codes/constraint")
    String constraint(@RequestParam String name, @RequestParam int broad) {
        try {
            return insert(name);
        }
        catch (DataIntegrityViolationException ex) {
            if (broad == 0) {
                return "integrity:" + ex.getMessage().toLowerCase().contains("generated_codes");
            }
            DataAccessException base = ex;
            return "data-access:" + (base instanceof RuntimeException);
        }
        catch (DataAccessException ex) {
            return "unexpected:" + ex.getClass().getName();
        }
    }

    @GetMapping("/codes/{id}")
    String get(@PathVariable int id) {
        return codes.findById(id).map(GeneratedCode::getDisplayName).orElse("absent");
    }

    @GetMapping("/codes/cached")
    String cached() {
        Collection<GeneratedCode> result = search.findAll();
        int count = 0;
        for (GeneratedCode ignored : result) count++;
        return (result == search.findAll()) + ":" + count;
    }

    @GetMapping("/codes/cached-page")
    String cachedPage(@RequestParam int page, @RequestParam int size) {
        Page<GeneratedCode> result = search.findAll(PageRequest.of(page, size));
        return (result == search.findAll(PageRequest.of(page, size))) + ":" + result.getTotalElements()
            + ":" + result.getNumberOfElements();
    }

    @GetMapping("/codes/search")
    String search(@RequestParam String name) {
        return "matches=" + search.findByDisplayNameStartingWith(name, PageRequest.of(0, 8)).getTotalElements();
    }
}
