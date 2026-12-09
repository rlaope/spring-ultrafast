package probe;

import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import java.io.IOException;
import java.util.List;
import org.springframework.beans.factory.annotation.Value;
import org.springframework.boot.context.properties.ConfigurationProperties;
import org.springframework.boot.context.properties.EnableConfigurationProperties;
import org.springframework.web.servlet.config.annotation.CorsRegistry;
import org.springframework.web.servlet.config.annotation.WebMvcConfigurer;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Bean;
import org.springframework.context.annotation.Configuration;
import org.springframework.http.HttpMethod;
import org.springframework.http.HttpStatus;
import org.springframework.security.authentication.AbstractAuthenticationToken;
import org.springframework.security.config.annotation.web.builders.HttpSecurity;
import org.springframework.security.config.annotation.web.configuration.WebSecurityCustomizer;
import org.springframework.security.config.annotation.web.configurers.AbstractHttpConfigurer;
import org.springframework.security.config.http.SessionCreationPolicy;
import org.springframework.security.core.annotation.AuthenticationPrincipal;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.security.web.SecurityFilterChain;
import org.springframework.security.web.authentication.UsernamePasswordAuthenticationFilter;
import org.springframework.stereotype.Component;
import org.springframework.web.bind.annotation.ExceptionHandler;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RestController;
import org.springframework.web.bind.annotation.ControllerAdvice;
import org.springframework.web.bind.annotation.ResponseBody;
import org.springframework.web.bind.annotation.ResponseStatus;
import org.springframework.web.filter.OncePerRequestFilter;

@SpringBootApplication
public class SecurityProbe {
    public static void main(String[] args) {
        SpringApplication.run(SecurityProbe.class, args);
    }
}

@Configuration
@EnableConfigurationProperties(ProbeCorsProperties.class)
class PolicyConfiguration implements WebMvcConfigurer {
    private final ProbeCorsProperties cors;

    PolicyConfiguration(ProbeCorsProperties cors) { this.cors = cors; }

    @Override
    public void addCorsMappings(CorsRegistry registry) {
        registry.addMapping("/**")
                .allowedMethods("GET", "HEAD", "POST", "DELETE", "PUT")
                .allowedOrigins(cors.getAllowedOrigins().toArray(new String[0]))
                .allowedHeaders("*")
                .allowCredentials(true);
    }

    @Bean
    WebSecurityCustomizer webSecurityCustomizer() {
        return web -> web.ignoring().requestMatchers(HttpMethod.POST, "/ignored");
    }

    @Bean
    SecurityFilterChain securityFilterChain(HttpSecurity http, TokenVerifier verifier,
                                            @Value("${probe.stateless:true}") String stateless) throws Exception {
        http.csrf(AbstractHttpConfigurer::disable);
        http.cors(cors -> {});
        http.formLogin(AbstractHttpConfigurer::disable);
        http.logout(AbstractHttpConfigurer::disable);
        if ("true".equals(stateless)) {
            http.sessionManagement(session -> session.sessionCreationPolicy(SessionCreationPolicy.STATELESS));
        }
        http.exceptionHandling(errors -> errors
                .authenticationEntryPoint((request, response, problem) -> response.setStatus(401))
                .accessDeniedHandler((request, response, problem) -> response.setStatus(403)));
        http.addFilterBefore(new TokenFilter(verifier), UsernamePasswordAuthenticationFilter.class);
        http.authorizeHttpRequests(requests -> requests
                .requestMatchers(HttpMethod.GET, "/public", "/anonymous").permitAll()
                .requestMatchers(HttpMethod.GET, "/denied").denyAll()
                .anyRequest().authenticated());
        return http.build();
    }
}

@ConfigurationProperties("probe.cors")
class ProbeCorsProperties {
    private final List<String> allowedOrigins;

    ProbeCorsProperties(List<String> allowedOrigins) { this.allowedOrigins = allowedOrigins; }

    List<String> getAllowedOrigins() { return allowedOrigins; }
}

@Component
class TokenVerifier {
    boolean accepts(String header) {
        return FixtureJwtMac.accepts(header);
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
    private final FixturePrincipal principal = new FixturePrincipal("alice");

    public Object getPrincipal() { return principal; }
    public Object getCredentials() { return null; }
}

record FixturePrincipal(String name) {}

@RestController
class ProbeController {
    private final FixtureRecords records;

    ProbeController(FixtureRecords records) { this.records = records; }

    @GetMapping("/secured-record")
    String securedRecord(@AuthenticationPrincipal FixturePrincipal principal) {
        return principal.name().concat(":").concat(records.labelFor(1L));
    }

    @GetMapping("/public")
    String publicRoute() { return "public"; }

    @GetMapping("/private")
    String privateRoute(@AuthenticationPrincipal FixturePrincipal principal) {
        return principal == SecurityContextHolder.getContext().getAuthentication().getPrincipal()
                ? principal.name() : "different reference";
    }

    @GetMapping("/anonymous")
    String anonymousRoute(@AuthenticationPrincipal String principal) { return principal; }

    @GetMapping("/type-mismatch")
    String mismatch(@AuthenticationPrincipal String principal) {
        return principal == null ? "null" : principal;
    }

    @GetMapping("/strict-type")
    String strictType(@AuthenticationPrincipal(errorOnInvalidType = true) String principal) {
        return "must never run";
    }

    @GetMapping("/denied")
    String deniedRoute() { return "must never run"; }

    @PostMapping("/ignored")
    String ignoredRoute() { return "ignored"; }
}

@ControllerAdvice
class PrincipalErrors {
    @ExceptionHandler(ClassCastException.class)
    @ResponseStatus(HttpStatus.NOT_FOUND)
    @ResponseBody
    String incompatiblePrincipal() { return "incompatible principal"; }
}
