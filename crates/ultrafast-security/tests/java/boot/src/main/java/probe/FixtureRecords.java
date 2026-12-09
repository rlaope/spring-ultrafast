package probe;

import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;

public interface FixtureRecords extends JpaRepository<FixtureRecord, Long> {
    @Query("select r.name from FixtureRecord r where r.id = ?1")
    String labelFor(long id);
}
