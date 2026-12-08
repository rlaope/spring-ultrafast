package example;

import java.util.Collection;
import java.util.Optional;
import jakarta.persistence.*;
import lombok.Data;
import lombok.Getter;
import lombok.RequiredArgsConstructor;
import org.springframework.beans.factory.annotation.Autowired;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;
import org.springframework.data.repository.query.Param;
import org.springframework.stereotype.Component;
import org.springframework.stereotype.Repository;
import org.springframework.stereotype.Service;
import org.springframework.transaction.annotation.Transactional;
import org.springframework.web.bind.annotation.*;

@Component("helper")
class Helper {}

@Service("billing")
@RequiredArgsConstructor
class Billing {
    private final Helper helper;

    @Transactional(readOnly = true)
    String read() { return "database-backed"; }
}

@Repository
class ManualRepository {
    private final Helper helper;

    @Autowired
    ManualRepository(Helper dependency) { this.helper = dependency; }
}

@RestController
@RequestMapping(path = {"/api", "/v2"})
class Api {
    private static final String ROUTE_FILTER = "X-Mode=review";
    private final Billing billing;
    private final String greeting;

    Api(Billing billing, @Value("${fixture.greeting:hi}") String greeting) {
        this.billing = billing;
        this.greeting = greeting;
    }

    @GetMapping(value = {"/ready", "/live"}, params = "format=text")
    String ready() { return "ok"; }

    @RequestMapping(path = "/stub/{id}", method = RequestMethod.PATCH)
    @Transactional(readOnly = true)
    String notYet(@PathVariable int id) { throw new IllegalStateException("replace me"); }

    @GetMapping(path = "/narrow", headers = ROUTE_FILTER)
    String narrow() { return "wrong if route filter is discarded"; }
}

@Data
class Counter {
    private final int initial;
    private int current;
}

class FieldAccessors {
    @Getter private int value;
}

record Message(String text, boolean ready) {}

@Entity
@Table(name = "widgets")
class Widget {
    @Id @GeneratedValue(strategy = GenerationType.IDENTITY) Integer id;
    @Column(name = "title") String name;
}

interface Widgets extends JpaRepository<Widget, Integer> {
    Collection<Widget> findByName(String name);
    @Query(value = "SELECT id, title FROM widgets WHERE title = :name", nativeQuery = true)
    Optional<Widget> exact(@Param("name") String name);
    @Query("SELECT w FROM Widget w")
    Collection<Widget> custom();
}
