import java.time.LocalDate;
import java.time.format.DateTimeFormatter;

public class DateFormatProbe {
    public static void main(String[] args) {
        final String pattern = "yyyy-" + "MM-dd";
        DateTimeFormatter format = DateTimeFormatter.ofPattern(pattern);
        System.out.println(LocalDate.of(2024, 2, 29).format(format));
        System.out.println(LocalDate.of(4, 3, 9).format(format));
        System.out.println(LocalDate.of(0, 1, 1).format(format));
        System.out.println(LocalDate.of(-7, 9, 11).format(format));
        System.out.println(LocalDate.of(10000, 11, 30).format(format));
        System.out.println(LocalDate.of(-999999999, 1, 1).format(format));
        System.out.println(format.toString());
        System.out.println(DateTimeFormatter.ofPattern("yyyy-MM-dd") == format);
        try { LocalDate.of(2020, 1, 2).format(null); }
        catch (NullPointerException error) { System.out.println("null formatter"); }
    }
}
