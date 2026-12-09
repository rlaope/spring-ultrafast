import java.util.Collection;
import java.util.Collections;
import org.springframework.security.authentication.AbstractAuthenticationToken;
import org.springframework.security.core.Authentication;
import org.springframework.security.core.GrantedAuthority;
import org.springframework.security.core.authority.SimpleGrantedAuthority;
import org.springframework.security.core.context.SecurityContext;
import org.springframework.security.core.context.SecurityContextHolder;

public class AuthenticationHostProbe {
    static final class ProbeToken extends AbstractAuthenticationToken {
        private final Object principal;
        private final String credentials;

        ProbeToken(Collection<? extends GrantedAuthority> authorities, Object principal, String credentials) {
            super(authorities);
            this.principal = principal;
            this.credentials = credentials;
        }

        public Object getPrincipal() { return principal; }
        public Object getCredentials() { return credentials; }
    }

    public static void main(String[] args) {
        SecurityContext first = SecurityContextHolder.getContext();
        System.out.println(first == SecurityContextHolder.getContext());
        System.out.println(first.getAuthentication() == null);
        String principal = new String(new char[] {'u', 's', 'e', 'r'});
        String credentials = new String(new char[] {'o', 'p', 'a', 'q', 'u', 'e'});
        GrantedAuthority authority = new SimpleGrantedAuthority("USER");
        System.out.println(authority.getAuthority());
        ProbeToken token = new ProbeToken(Collections.singleton(authority), principal, credentials);
        System.out.println(!token.isAuthenticated());
        token.setAuthenticated(true);
        first.setAuthentication(token);
        Authentication actual = SecurityContextHolder.getContext().getAuthentication();
        System.out.println(actual == token);
        System.out.println(actual.getPrincipal() == principal);
        System.out.println(actual.getCredentials() == credentials);
        System.out.println(actual.isAuthenticated());
        actual.setAuthenticated(false);
        System.out.println(!actual.isAuthenticated());
        SecurityContextHolder.clearContext();
        SecurityContext second = SecurityContextHolder.getContext();
        System.out.println(second != first);
        System.out.println(second.getAuthentication() == null);
        System.out.println(first.getAuthentication() == token);
        first.setAuthentication(null);
        System.out.println(first.getAuthentication() == null);
        try {
            new ProbeToken(Collections.singleton(null), null, null);
        }
        catch (IllegalArgumentException ex) {
            System.out.println(ex.getMessage());
        }
        System.out.println(!new ProbeToken(null, null, null).isAuthenticated());
    }
}
