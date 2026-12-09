import java.io.Reader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.Connection;
import java.sql.DriverManager;
import org.h2.tools.RunScript;

// Database oracle only: it executes the original SQL on Java H2, not Spring MVC.
class H2Oracle {
    public static void main(String[] files) throws Exception {
        if (files.length != 2) {
            throw new IllegalArgumentException("expected original PetClinic schema and data paths");
        }
        try (Connection db = DriverManager.getConnection("jdbc:h2:mem:petclinic")) {
            for (String file : files) {
                try (Reader sql = Files.newBufferedReader(Path.of(file))) {
                    RunScript.execute(db, sql);
                }
            }
            try (var stmt = db.createStatement(); var vet = stmt.executeQuery("""
                    SELECT v.id, v.first_name, v.last_name, s.name
                    FROM vets v LEFT JOIN vet_specialties vs ON vs.vet_id = v.id
                    LEFT JOIN specialties s ON s.id = vs.specialty_id
                    ORDER BY v.id, s.name
                    """)) {
                while (vet.next()) {
                    var specialty = vet.getString(4);
                    System.out.printf("%d\t%s\t%s\t%s%n", vet.getInt(1), vet.getString(2), vet.getString(3),
                            specialty == null ? "-" : specialty);
                }
            }
        }
    }
}
