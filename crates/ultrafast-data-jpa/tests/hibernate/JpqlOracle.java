import jakarta.persistence.*;
import org.hibernate.boot.MetadataSources;
import org.hibernate.boot.registry.StandardServiceRegistryBuilder;
import org.hibernate.resource.jdbc.spi.StatementInspector;

import java.nio.file.Files;
import java.nio.file.Path;
import java.sql.PreparedStatement;
import java.util.Arrays;
import java.util.List;
import java.util.stream.Collectors;

class JpqlOracle {
    @Entity(name = "Owner") @Table(name = "owners")
    public static class Owner {
        @Id int id;
        @Column(name = "last_name") String lastName;
        @OneToMany(mappedBy = "owner") List<Pet> pets;
    }

    @Entity(name = "Pet") @Table(name = "pets")
    public static class Pet {
        @Id int id;
        String name;
        @ManyToOne @JoinColumn(name = "owner_id") Owner owner;
    }

    @Entity(name = "Media") @Table(name = "media")
    public static class Media {
        @Id int id;
        String genre;
        @Column(name = "user_id") int user;
    }

    public static void main(String[] args) throws Exception {
        String fixture = Files.readString(Path.of(args[0]));
        List<String> cases = Files.readAllLines(Path.of(args[1]));
        var registry = new StandardServiceRegistryBuilder()
                .applySetting("hibernate.connection.url", System.getenv("JDBC_URL"))
                .applySetting("hibernate.connection.username", System.getenv("PGUSER"))
                .applySetting("hibernate.connection.password", System.getenv("PGPASSWORD"))
                .applySetting("hibernate.connection.pool_size", "1")
                .applySetting("hibernate.session_factory.statement_inspector", (StatementInspector) sql -> {
                    System.err.println("Hibernate SQL: " + sql);
                    return sql;
                }).build();
        try (var factory = new MetadataSources(registry).addAnnotatedClasses(Owner.class)
                .addAnnotatedClasses(Pet.class).addAnnotatedClasses(Media.class)
                .buildMetadata().buildSessionFactory(); var session = factory.openSession()) {
            var tx = session.beginTransaction();
            session.doWork(connection -> {
                for (String sql : fixture.split(";")) {
                    if (!sql.isBlank()) {
                        try (PreparedStatement statement = connection.prepareStatement(sql)) {
                            statement.execute();
                        }
                    }
                }
            });
            for (String line : cases) {
                String[] spec = line.split("\\|", -1);
                var query = session.createQuery(spec[1], Object.class);
                if (spec[0].equals("groups")) {
                    query.setParameter("skip", "Milo").setParameter("min", 0L);
                } else if (spec[0].startsWith("genres")) {
                    query.setParameter(1, 1);
                    if (spec[0].equals("genres-page")) query.setMaxResults(1).setFirstResult(1);
                } else if (spec[0].equals("owners")) {
                    query.setParameter("pattern", "O'%");
                }
                System.out.println(spec[0] + "=" + query.getResultList().stream()
                    .map(row -> spec[0].startsWith("fetch") ? formatFetch((Owner) row) : format(row))
                    .collect(Collectors.joining(";")));
            }
            tx.rollback();
        } finally {
            StandardServiceRegistryBuilder.destroy(registry);
        }
    }

    private static String formatFetch(Owner owner) {
        return format(owner) + ":" + owner.pets.stream().map(pet -> pet.name).sorted()
            .collect(Collectors.joining(","));
    }

    private static String format(Object row) {
        if (row instanceof Object[] tuple) {
            return Arrays.stream(tuple).map(JpqlOracle::format).collect(Collectors.joining(","));
        }
        if (row instanceof Owner owner) return owner.id + "," + owner.lastName;
        return String.valueOf(row);
    }
}
