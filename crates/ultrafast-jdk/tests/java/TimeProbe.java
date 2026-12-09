import java.time.DateTimeException;
import java.time.Instant;
import java.time.LocalDate;
import java.time.temporal.Temporal;

public class TimeProbe {
    public static void main(String[] args) {
        LocalDate leap = LocalDate.of(2000, 2, 28).plusDays(1);
        System.out.println(leap.toString());
        System.out.println(leap.plusDays(1).toString());
        System.out.println(LocalDate.of(1900, 3, 1).plusDays(-1).toString());
        System.out.println(LocalDate.of(-1, 12, 31).plusDays(1).toString());
        System.out.println(leap.plusDays(0) == leap);
        System.out.println(leap.isAfter(leap.plusDays(-1)));
        System.out.println(leap.isAfter(leap));
        Temporal today = LocalDate.now();
        System.out.println(today instanceof LocalDate);
        System.out.println(leap.isAfter((LocalDate) today));
        System.out.println(LocalDate.of(-999999999, 1, 1).plusDays(1).toString());
        System.out.println(LocalDate.of(999999999, 12, 31).plusDays(-1).toString());
        System.out.println(leap.equals(LocalDate.of(2000, 2, 29)));
        System.out.println(leap.hashCode());
        try {
            LocalDate.of(999999999, 12, 31).plusDays(1);
            System.out.println("unexpected success");
        } catch (DateTimeException expected) {
            System.out.println("date range");
        }
        try {
            LocalDate.of(2023, 2, 29);
            System.out.println("unexpected success");
        } catch (DateTimeException expected) {
            System.out.println("invalid leap day");
        }
        Instant instant = Instant.ofEpochSecond(1, -1);
        System.out.println(instant.getEpochSecond());
        System.out.println(instant.toString());
        System.out.println(Instant.ofEpochSecond(-1, 500000000).toString());
        System.out.println(Instant.ofEpochSecond(0, 0).toString());
        System.out.println(Instant.ofEpochSecond(253402300800L, 1234000).toString());
        System.out.println(Instant.ofEpochSecond(-62198755200L, 0).toString());
        System.out.println(Instant.ofEpochSecond(-31557014167219200L, 0).toString());
        System.out.println(Instant.ofEpochSecond(31556889864403199L, 999999999).toString());
        System.out.println(instant.equals(Instant.ofEpochSecond(0, 999999999)));
        System.out.println(instant.hashCode());
        System.out.println(Instant.now().getEpochSecond() > 0);
        try {
            Instant.ofEpochSecond(31556889864403200L, 0);
            System.out.println("unexpected success");
        } catch (DateTimeException expected) {
            System.out.println("instant range");
        }
    }
}
