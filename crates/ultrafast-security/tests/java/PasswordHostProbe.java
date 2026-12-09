import org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder;
import org.springframework.security.crypto.password.PasswordEncoder;

public class PasswordHostProbe {
    public static void main(String[] args) {
        PasswordEncoder encoder = new BCryptPasswordEncoder();
        String password = "ultrafast-\u00e9-\ud83d\ude80";
        String first = encoder.encode(password);
        String second = encoder.encode(password);
        System.out.println(first.startsWith("$2a$10$"));
        System.out.println(first.length());
        System.out.println(!first.equals(second));
        System.out.println(encoder.matches(password, first));
        System.out.println(encoder.matches(password, second));
        System.out.println(encoder.matches(password + "!", first));
        System.out.println(encoder.encode(null) == null);
        System.out.println(encoder.matches(null, first));
        System.out.println(encoder.matches(password, null));
        System.out.println(encoder.matches("", encoder.encode("")));
        System.out.println(encoder.matches(password, "not bcrypt"));
        String prefix = "012345678901234567890123456789012345678901234567890123456789012345678901";
        String full = encoder.encode(prefix);
        System.out.println(encoder.matches(prefix + "x", full));
        try {
            encoder.encode(prefix + "x");
        }
        catch (IllegalArgumentException ex) {
            System.out.println(ex.getMessage());
        }
        System.out.println(encoder.matches("\ud800", encoder.encode("?")));
        // Fixed vectors from upstream BCryptTests / BCryptPasswordEncoderTests.
        String legacy = "$2$05$......................bvpG2UfzdyW/S0ny/4YyEZrmczoJfVm";
        String zero = "$2a$00$9N8N35BVs5TLqGL3pspAte5OWWA2a2aZIs.EGp7At7txYakFERMue";
        String normal = "$2a$10$oXYO6/UvbsH5rQEraBkl6uheccBqdB3n.RaWbrimog9hS2GX4lo/O";
        System.out.println(encoder.matches("password", legacy));
        System.out.println(encoder.matches("password", zero));
        System.out.println(encoder.matches("wrong", zero));
        System.out.println(encoder.matches("123456789012345678901234567890123456789012345678901234567890123456789012", normal));
        try {
            encoder.matches("password", "$2a$03$9N8N35BVs5TLqGL3pspAte5OWWA2a2aZIs.EGp7At7txYakFERMue");
        }
        catch (IllegalArgumentException ex) {
            System.out.println(ex.getMessage());
        }
    }
}
