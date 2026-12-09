package example.minimvc;

import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;

public interface Entries extends JpaRepository<Entry, Long> {
    Page<Entry> findByNameStartingWith(String prefix, Pageable pageable);

    @Query("select e.name from Entry e where e.id = ?1")
    String labelFor(long id);
}
