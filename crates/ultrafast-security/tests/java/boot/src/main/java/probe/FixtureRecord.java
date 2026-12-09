package probe;

import jakarta.persistence.Entity;
import jakarta.persistence.Id;
import jakarta.persistence.Table;

@Entity
@Table(name = "fixture_records")
public class FixtureRecord {
    @Id
    private Long id;
    private String name;

    protected FixtureRecord() {}
    public Long getId() { return id; }
    public String getName() { return name; }
}
