import org.springframework.security.config.Customizer;
import org.springframework.security.core.authority.SimpleGrantedAuthority;

public class SecurityHostProbe {
    static class Box {
        String value;
        Box(String value) { this.value = value; }
        void record(Box from) { this.value = from.value; }
    }

    public static void main(String[] args) {
        var role = new SimpleGrantedAuthority(" ROLE_OWNER ");
        Object object = role;
        System.out.println(role.getAuthority());
        System.out.println(object);
        System.out.println(object.equals(new SimpleGrantedAuthority(" ROLE_OWNER ")));
        System.out.println(object.equals(new SimpleGrantedAuthority("ROLE_OWNER")));
        System.out.println(object.equals(null));
        System.out.println(object.hashCode());
        System.out.println(new SimpleGrantedAuthority("\u00a0").getAuthority());
        for (String invalid : new String[]{null, "", " \r\t", "\u2003"}) {
            try {
                new SimpleGrantedAuthority(invalid);
            } catch (IllegalArgumentException failure) {
                System.out.println(failure.getMessage());
            }
        }
        var box = new Box("initial");
        Customizer<Box> defaults = Customizer.withDefaults();
        defaults.customize(box);
        defaults.customize(null);
        System.out.println(box.value);
        String suffix = args[0];
        Customizer<Box> lambda = b -> b.value = b.value + suffix;
        lambda.customize(box);
        System.out.println(box.value);
        Box destination = new Box("new");
        Customizer<Box> reference = destination::record;
        reference.customize(box);
        System.out.println(destination.value);
        RuntimeException sentinel = new RuntimeException("sentinel");
        Customizer<Box> failing = b -> { throw sentinel; };
        try {
            failing.customize(box);
        } catch (RuntimeException failure) {
            System.out.println(failure == sentinel);
        }
    }
}
