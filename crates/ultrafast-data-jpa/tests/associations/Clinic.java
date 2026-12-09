package fixture;

import java.time.LocalDate;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.LinkedHashSet;
import java.util.Set;
import jakarta.persistence.*;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.data.jpa.repository.JpaRepository;
import org.springframework.data.jpa.repository.Query;
import org.springframework.data.domain.Page;
import org.springframework.data.domain.Pageable;
import org.springframework.data.domain.PageRequest;
import org.springframework.data.repository.Repository;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.RestController;

@SpringBootApplication
public class Clinic {
    public static void main(String[] args) { SpringApplication.run(Clinic.class, args); }
}

@MappedSuperclass
class Key {
    @Id @GeneratedValue(strategy = GenerationType.IDENTITY)
    Integer id;
}

@Entity @Table(name = "owners")
class Owner extends Key {
    String name;
    @OneToMany(fetch = FetchType.EAGER, cascade = CascadeType.ALL)
    @JoinColumn(name = "owner_id") @OrderBy("name")
    final List<Pet> pets = new ArrayList<>();
}

@Entity @Table(name = "pets")
class Pet extends Key {
    String name;
    @ManyToOne @JoinColumn(name = "type_id") PetType type;
    @OneToMany(fetch = FetchType.EAGER, cascade = CascadeType.ALL)
    @JoinColumn(name = "pet_id") @OrderBy("date ASC")
    final Set<Visit> visits = new LinkedHashSet<>();
}

@Entity @Table(name = "types")
class PetType extends Key { String name; }

@Entity @Table(name = "visits")
class Visit extends Key {
    @Column(name = "visit_date") LocalDate date;
    String description;
}

@Entity @Table(name = "vets")
class Vet extends Key {
    String name;
    @ManyToMany(fetch = FetchType.EAGER)
    @JoinTable(name = "vet_specialties", joinColumns = @JoinColumn(name = "vet_id"),
               inverseJoinColumns = @JoinColumn(name = "specialty_id"))
    Set<Specialty> specialties;
}

@Entity @Table(name = "specialties")
class Specialty extends Key { String name; }

interface Owners extends JpaRepository<Owner, Integer> {
    java.util.Optional<Owner> findById(Integer id);
}
interface Vets extends Repository<Vet, Integer> {
    Collection<Vet> findAll();
    Page<Vet> findAll(Pageable pageable);
}
interface PetTypes extends JpaRepository<PetType, Integer> {
    @Query("SELECT t FROM PetType t ORDER BY t.name")
    List<PetType> findPetTypes();
}

@RestController
class ClinicRoutes {
    private final Owners owners;
    private final Vets vets;
    private final PetTypes types;
    ClinicRoutes(Owners owners, Vets vets, PetTypes types) {
        this.owners = owners; this.vets = vets; this.types = types;
    }

    @GetMapping("/owner")
    public String owner() { return display(owners.findById(1).get()); }

    @GetMapping("/vets.txt")
    public String vets() {
        String text = "";
        for (Vet vet : vets.findAll()) {
            int seen = 0;
            for (Specialty specialty : vet.specialties) {
                if (specialty.name.equals("surgery")) seen += 1;
                if (specialty.name.equals("dentistry")) seen += 2;
            }
            text = text + vet.name + ":" + seen + ";";
        }
        return text;
    }

    @GetMapping("/page")
    public String page() {
        Page<Vet> page = vets.findAll(PageRequest.of(0, 1));
        return page.getTotalPages() + ":" + page.getContent().get(0).name;
    }

    @GetMapping("/types")
    public String types() { return types.findPetTypes().get(0).name; }

    @GetMapping("/add-visit")
    public String addVisit() {
        Owner owner = owners.findById(1).get();
        Visit newVisit = new Visit();
        newVisit.description = "middle";
        newVisit.date = LocalDate.of(2026, 2, 2);
        owner.pets.iterator().next().visits.add(newVisit);
        owners.saveAndFlush(owner);
        return "saved";
    }

    private String display(Owner owner) {
        String text = owner.name;
        for (Pet pet : owner.pets) {
            text = text + ";" + pet.name + "(" + (pet.type == null ? "-" : pet.type.name) + ")";
            for (Visit visit : pet.visits) text = text + ":" + visit.description + "@" + visit.date.toString();
        }
        return text;
    }
}
