import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;

public class CharsetProbe {
    public static void main(String[] args) {
        Charset utf8 = StandardCharsets.UTF_8;
        System.out.println(utf8 == StandardCharsets.UTF_8);
        byte[] encoded = "Aé🦀".getBytes(utf8);
        for (byte b : encoded) {
            System.out.println((int) b);
        }
        System.out.println("".getBytes(utf8).length);
        byte[] malformed = "😀".substring(1).concat("x").getBytes(utf8);
        for (byte b : malformed) {
            System.out.println((int) b);
        }
        byte[] distinct = "a".getBytes(utf8);
        distinct[0] = 0;
        System.out.println((int) "a".getBytes(utf8)[0]);
        try {
            "a".getBytes((Charset) null);
            System.out.println("unexpected success");
        } catch (NullPointerException expected) {
            System.out.println("null charset");
        }
    }
}
