package org.springframework.samples.petclinic.vet;

import org.springframework.samples.petclinic.xml.XmlOracle;

/** Exercises the unchanged PetClinic JAXB types with Spring's real message converter. */
public class VetsXmlProbe {
    public static void main(String[] args) throws Exception {
        Vets vets = new Vets();
        System.out.println(XmlOracle.marshal(vets));
        Vet vet = new Vet();
        vet.setId(3);
        vet.setFirstName("A&B <C> \"quoted\" 'apostrophe' ü");
        vet.setLastName("East\rWest");
        Specialty zebra = new Specialty();
        zebra.setId(2);
        zebra.setName("surgery");
        Specialty alpha = new Specialty();
        alpha.setId(1);
        alpha.setName("dentistry");
        vet.addSpecialty(zebra);
        vet.addSpecialty(alpha);
        vets.getVetList().add(vet);
        Vet noSpecialties = new Vet();
        noSpecialties.setId(4);
        noSpecialties.setFirstName("");
        vets.getVetList().add(noSpecialties);
        System.out.println(XmlOracle.marshal(vets));
    }
}
