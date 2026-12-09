package probe;

import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import java.io.IOException;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.http.HttpMethod;
import org.springframework.security.authentication.AbstractAuthenticationToken;
import org.springframework.security.config.annotation.web.builders.HttpSecurity;
import org.springframework.security.config.annotation.web.configuration.WebSecurityCustomizer;
import org.springframework.security.config.annotation.web.configurers.AbstractHttpConfigurer;
import org.springframework.security.config.http.SessionCreationPolicy;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.security.web.SecurityFilterChain;
import org.springframework.security.web.authentication.UsernamePasswordAuthenticationFilter;
import org.springframework.stereotype.Component;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RestController;
import org.springframework.web.filter.OncePerRequestFilter;

@SpringBootApplication
public class SecurityProbe {
    public static void main(String[] args) {
        SpringApplication.run(SecurityProbe.class, args);
    }
}

@Configuration(proxyBeanMethods = false)
class PolicyConfiguration {
    @Bean
    WebSecurityCustomizer webSecurityCustomizer() {
        return web -> web.ignoring().requestMatchers(HttpMethod.POST, "/ignored");
    }

    @Bean
    SecurityFilterChain securityFilterChain(HttpSecurity http, TokenVerifier verifier) throws Exception {
        http.csrf(AbstractHttpConfigurer::disable);
        http.formLogin(AbstractHttpConfigurer::disable);
        http.logout(AbstractHttpConfigurer::disable);
        http.sessionManagement(session -> session.sessionCreationPolicy(SessionCreationPolicy.STATELESS));
        http.exceptionHandling(errors -> errors
                .authenticationEntryPoint((request, response, problem) -> response.setStatus(401))
                .accessDeniedHandler((request, response, problem) -> response.setStatus(403)));
        http.addFilterBefore(new TokenFilter(verifier), UsernamePasswordAuthenticationFilter.class);
        http.authorizeHttpRequests(requests -> requests
                .requestMatchers(HttpMethod.GET, "/public").permitAll()
                .requestMatchers(HttpMethod.GET, "/denied").denyAll()
                .anyRequest().authenticated());
        return http.build();
    }
}

@Component
class TokenVerifier {
    boolean accepts(String header) {
        // An opaque fixture credential shaped like a compact JWT. Never accepted by RealWorld.
        return "Bearer eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhbGljZSJ9.fixture".equals(header);
    }
}

class TokenFilter extends OncePerRequestFilter {
    private final TokenVerifier verifier;

    TokenFilter(TokenVerifier verifier) { this.verifier = verifier; }

    @Override
    protected void doFilterInternal(HttpServletRequest request, HttpServletResponse response,
                                    FilterChain downstream) throws ServletException, IOException {
        if (verifier.accepts(request.getHeader("Authorization"))) {
            SecurityContextHolder.getContext().setAuthentication(new FixtureToken());
        }
        if ("stop".equals(request.getHeader("X-Fixture"))) {
            response.setStatus(202);
            return;
        }
        downstream.doFilter(request, response);
        if ("after".equals(request.getHeader("X-Fixture")) && response.getStatus() == 200) {
            response.setStatus(201);
        }
    }
}

class FixtureToken extends AbstractAuthenticationToken {
    FixtureToken() {
        super((java.util.Collection<org.springframework.security.core.GrantedAuthority>) null);
        setAuthenticated(true);
    }
    public Object getPrincipal() { return "alice"; }
    public Object getCredentials() { return null; }
}

@RestController
class ProbeController {
    @GetMapping("/public")
    String publicRoute() { return "public"; }

    @GetMapping("/private")
    String privateRoute() { return "private"; }

    @GetMapping("/denied")
    String deniedRoute() { return "must never run"; }

    @PostMapping("/ignored")
    String ignoredRoute() { return "ignored"; }
}
