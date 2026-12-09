import java.time.DateTimeException;
import java.time.Instant;
import java.time.ZoneId;
import java.time.ZonedDateTime;
import java.time.zone.ZoneRulesException;

public class ZoneProbe {
    private static ZonedDateTime show(String id, long seconds, long nanos) {
        ZoneId zone = ZoneId.of(id);
        Instant instant = Instant.ofEpochSecond(seconds, nanos);
        ZonedDateTime time = instant.atZone(zone);
        System.out.println(zone.getId());
        System.out.println(time.toString());
        System.out.println(time.getZone() == zone);
        System.out.println(time.toInstant().equals(instant));
        return time;
    }

    public static void main(String[] args) {
        show("Asia/Seoul", 0L, 0L);
        show("Asia/Seoul", -2500000000L, 120000000L);
        show("America/New_York", 1710053999L, 0L);
        show("America/New_York", 1710054000L, 0L);
        show("America/New_York", 1730613599L, 0L);
        show("America/New_York", 1730613600L, 0L);
        show("Europe/Dublin", 16742376000L, 1L);
        show("Australia/Lord_Howe", 16757539200L, 20000L);
        show("America/Asuncion", 1751328000L, 0L);
        show("US/Eastern", 0L, 0L);
        show("UTC+9", 0L, 0L);
        show("UT-00", 0L, 0L);
        show("GMT", 0L, 0L);
        show("-013015", 0L, 0L);
        show("+18:00", 0L, 0L);
        show("Z", 0L, 0L);
        show("Z", -31557014135596800L, 0L);
        System.out.println(ZoneId.of("+01") == ZoneId.of("+01:00"));
        System.out.println(ZoneId.of("+01:01") == ZoneId.of("+01:01"));
        System.out.println(ZoneId.of("UTC").equals(ZoneId.of("GMT")));
        System.out.println(ZoneId.of("+00").equals(ZoneId.of("Z")));
        Object erasedZone = ZoneId.of("UTC+9");
        System.out.println(erasedZone.toString());
        System.out.println(erasedZone.hashCode());
        ZonedDateTime time = Instant.ofEpochSecond(0L, 0L).atZone(ZoneId.of("UTC+9"));
        Object erasedTime = time;
        System.out.println(erasedTime.equals(Instant.ofEpochSecond(0L, 0L).atZone(ZoneId.of("UTC+09"))));
        System.out.println(erasedTime.equals(Instant.ofEpochSecond(0L, 0L).atZone(ZoneId.of("+09"))));
        System.out.println(erasedTime.toString());
        System.out.println(erasedTime.hashCode());
        try { ZoneId.of("America/NotHere"); } catch (ZoneRulesException error) { System.out.println("unknown zone"); }
        try { ZoneId.of("GMT+18:01"); } catch (DateTimeException error) { System.out.println("offset out of range"); }
        try { ZoneId.of("Europe/París"); } catch (DateTimeException error) { System.out.println("invalid ID"); }
        try { ZoneId.of(null); } catch (NullPointerException error) { System.out.println("null ID"); }
        try { Instant.ofEpochSecond(0L, 0L).atZone(null); } catch (NullPointerException error) { System.out.println("null zone"); }
        try { Instant.ofEpochSecond(-31557014135596800L, 0L).atZone(ZoneId.of("-01")); }
        catch (DateTimeException error) { System.out.println("local date out of range"); }
    }
}
