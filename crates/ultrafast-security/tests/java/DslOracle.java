import jakarta.servlet.Filter;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.mock.web.MockHttpServletResponse;
import org.springframework.mock.web.MockServletContext;
import org.springframework.security.config.annotation.web.builders.HttpSecurity;
import org.springframework.security.config.annotation.web.configuration.EnableWebSecurity;
import org.springframework.security.config.annotation.web.configuration.WebSecurityCustomizer;
import org.springframework.security.web.SecurityFilterChain;
import org.springframework.web.context.support.AnnotationConfigWebApplicationContext;

public class DslOracle {
    @Configuration(proxyBeanMethods = false)
    @EnableWebSecurity
    static class Security {
        @Bean SecurityFilterChain chain(HttpSecurity http) throws Exception { return DslHostProbe.chain(http); }
        @Bean WebSecurityCustomizer customizer() { return DslHostProbe.customizer(); }
    }

    public static void main(String[] args) throws Exception {
        MockServletContext servlet = new MockServletContext();
        try (var ctx = new AnnotationConfigWebApplicationContext()) {
            ctx.setServletContext(servlet);
            ctx.register(Security.class);
            ctx.refresh();
            Filter chain = ctx.getBean("springSecurityFilterChain", Filter.class);
            for (String pair : new String[]{"POST /users", "POST /users/login", "GET /users", "GET /profiles/a",
                    "GET /profiles/a/b", "GET /articles", "GET /articles/a/b", "POST /articles/a", "GET /denied",
                    "GET /private +", "GET /private"}) {
                String[] split = pair.split(" ");
                boolean signed = split.length == 3 || pair.equals("GET /denied");
                MockHttpServletRequest req = new MockHttpServletRequest(servlet, split[0], split[1]);
                MockHttpServletResponse res = new MockHttpServletResponse();
                if (signed) req.addHeader("X-Fixture", "fixture-ok");
                chain.doFilter(req, res, (request, response) -> ((jakarta.servlet.http.HttpServletResponse) response).setStatus(204));
                System.out.println(pair + "=" + res.getStatus());
            }
        }
    }
}
