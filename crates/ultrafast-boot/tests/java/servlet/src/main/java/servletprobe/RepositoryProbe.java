package servletprobe;

import jakarta.persistence.Entity;
import jakarta.persistence.Id;
import jakarta.persistence.Table;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import org.springframework.data.domain.PageRequest;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;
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
