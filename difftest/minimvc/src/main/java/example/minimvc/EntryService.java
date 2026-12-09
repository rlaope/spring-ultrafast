package example.minimvc;

import org.springframework.cache.annotation.Cacheable;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.PageRequest;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;

@Service
public class EntryService {
    private final Entries entries;
    private int cacheLoads;

    EntryService(Entries entries) { this.entries = entries; }

    @Transactional(readOnly = true)
    public Entry entry(long id) { return entries.findById(id).orElseThrow(MissingEntry::new); }

    @Transactional(readOnly = true)
    public String label(long id) {
        String label = entries.labelFor(id);
        if (label == null) throw new MissingEntry();
        return label;
    }

    @Transactional(readOnly = true)
    public Page<Entry> page(String prefix, int page, int size) {
        return entries.findByNameStartingWith(prefix, PageRequest.of(page, size));
    }

    @Transactional
    public void store(long id, String name, boolean rollback) {
        entries.save(new Entry(id, name));
        if (rollback) throw new MissingEntry();
    }

    @Cacheable("entry-count")
    public int countFor(long id) { return ++cacheLoads; }
}
