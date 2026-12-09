package org.springframework.samples.petclinic.vet;

import java.util.ArrayList;
import java.util.Comparator;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import java.util.stream.Collectors;
import jakarta.xml.bind.annotation.XmlElement;
import jakarta.xml.bind.annotation.XmlRootElement;

// Standalone XML writer fixture. The unchanged upstream ORM types are compiled
// separately by the runner and used as an independent JVM oracle.
@XmlRootElement
class Vets {
    private final List<Vet> vets = new ArrayList<>();
    @XmlElement
    public List<Vet> getVetList() { return vets; }
}

class Identity {
    private Integer id;
    public Integer getId() { return id; }
    public void setId(Integer id) { this.id = id; }
    public boolean isNew() { return id == null; }
}

class Person extends Identity {
    private String firstName;
    private String lastName;
    public String getFirstName() { return firstName; }
    public void setFirstName(String name) { firstName = name; }
    public String getLastName() { return lastName; }
    public void setLastName(String name) { lastName = name; }
}

class Vet extends Person {
    private final Set<Specialty> specialties = new HashSet<>();
    @XmlElement
    public List<Specialty> getSpecialties() {
        return specialties.stream().sorted(Comparator.comparing(Specialty::getName)).collect(Collectors.toList());
    }
    public int getNrOfSpecialties() { return specialties.size(); }
    public void addSpecialty(Specialty specialty) { specialties.add(specialty); }
}

class Specialty extends Identity {
    private String name;
    public String getName() { return name; }
    public void setName(String name) { this.name = name; }
}
