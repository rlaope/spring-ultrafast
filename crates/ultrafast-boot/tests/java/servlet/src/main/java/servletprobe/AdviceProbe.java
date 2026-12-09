package servletprobe;

import org.springframework.cache.annotation.Cacheable;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.bind.annotation.RestController;

@Service
class CatalogService {
    private final Catalog catalog;
    private int loads;
    CatalogService(Catalog catalog) { this.catalog = catalog; }

    @Cacheable("catalog-counts")
    public int count(long id) { return ++loads; }
    public int ownCounts(long id) { return count(id) + count(id); }

    @Transactional
    public void write(long id, String label, boolean fail) {
        catalog.save(new CatalogItem(id, label));
        if (fail) throw new MissingResult();
    }
    public void ownWrite(long id, String label) { write(id, label, true); }
}

@RestController
class AdviceProbe {
    private final CatalogService catalog;
    AdviceProbe(CatalogService catalog) { this.catalog = catalog; }

    @GetMapping("/advice/cache/{id}")
    String count(@PathVariable("id") long id) { return "loads=" + catalog.count(id); }

    @GetMapping("/advice/self-cache/{id}")
    String ownCounts(@PathVariable("id") long id) { return "sum=" + catalog.ownCounts(id); }

    @PostMapping("/advice/save/{id}")
    String save(@PathVariable("id") long id, @RequestParam("label") String label,
                @RequestParam(value = "fail", defaultValue = "false") boolean fail) {
        catalog.write(id, label, fail);
        return "saved";
    }

    @PostMapping("/advice/self-save/{id}")
    String ownSave(@PathVariable("id") long id, @RequestParam("label") String label) {
        catalog.ownWrite(id, label);
        return "saved";
    }
}
