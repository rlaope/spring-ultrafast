import java.util.Optional;
import org.springframework.http.HttpEntity;
import org.springframework.http.HttpHeaders;
import org.springframework.http.HttpMethod;
import org.springframework.http.HttpStatus;
import org.springframework.http.HttpStatusCode;
import org.springframework.http.ResponseEntity;

public class SpringHttpProbe {
    public static void main(String[] args) {
        String body = new String(new char[] {'M', 'i', 'l', 'o'});
        var ok = ResponseEntity.of(Optional.of(body));
        HttpEntity<String> entity = ok;
        HttpStatusCode status = ok.getStatusCode();
        System.out.println(status.value());
        System.out.println(entity.getBody() == body);
        System.out.println(ok.hasBody());
        var missing = ResponseEntity.of(Optional.<String>empty());
        System.out.println(missing.getStatusCode() == HttpStatus.NOT_FOUND);
        System.out.println(missing.getBody() == null);
        System.out.println(missing.hasBody());
        System.out.println(HttpStatus.NO_CONTENT.value());
        System.out.println(HttpStatus.NO_CONTENT.name());
        System.out.println(HttpStatus.NOT_FOUND.ordinal());
        System.out.println((Object) HttpStatus.NO_CONTENT);
        System.out.println(HttpHeaders.AUTHORIZATION);
        System.out.println(HttpMethod.GET.name());
        System.out.println(HttpMethod.POST.name());
        System.out.println((Object) HttpMethod.GET);
        System.out.println(HttpMethod.GET == HttpMethod.GET);
        System.out.println(HttpMethod.GET == HttpMethod.POST);
        System.out.println(((Object) HttpMethod.GET).equals(HttpMethod.GET));
        System.out.println(((Object) HttpMethod.GET).hashCode() == "GET".hashCode());
        var equal = ResponseEntity.of(Optional.of("Milo"));
        System.out.println(((Object) ok).equals(equal));
        System.out.println(((Object) ok).hashCode() == ((Object) equal).hashCode());
        System.out.println(((Object) ok).equals(missing));
        var a = ResponseEntity.of(Optional.of(new int[] {1, 2}));
        var b = ResponseEntity.of(Optional.of(new int[] {1, 2}));
        var c = ResponseEntity.of(Optional.of(new int[] {2, 1}));
        System.out.println(((Object) a).equals(b));
        System.out.println(((Object) a).hashCode() == ((Object) b).hashCode());
        System.out.println(((Object) a).equals(c));
        System.out.println((Object) ok);
        System.out.println((Object) missing);
        try { ResponseEntity.of((Optional<String>) null); }
        catch (IllegalArgumentException e) { System.out.println(e.getMessage()); }
    }
}
