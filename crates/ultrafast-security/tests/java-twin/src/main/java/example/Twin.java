package example;

import java.nio.charset.StandardCharsets;
import java.util.Map;
import jakarta.servlet.DispatcherType;
import javax.crypto.spec.SecretKeySpec;

import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.context.annotation.Bean;
import org.springframework.core.annotation.Order;
import org.springframework.security.config.Customizer;
import org.springframework.security.config.annotation.web.builders.HttpSecurity;
import org.springframework.security.config.annotation.web.configurers.AbstractHttpConfigurer;
import org.springframework.security.core.Authentication;
import org.springframework.security.core.userdetails.User;
import org.springframework.security.crypto.bcrypt.BCryptPasswordEncoder;
import org.springframework.security.oauth2.jwt.NimbusJwtDecoder;
import org.springframework.security.provisioning.InMemoryUserDetailsManager;
import org.springframework.security.web.SecurityFilterChain;
import org.springframework.security.web.csrf.CsrfToken;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RestController;

@SpringBootApplication
@RestController
public class Twin {
    public static void main(String[] args) {
        SpringApplication.run(Twin.class, args);
    }

    @Bean
    @Order(1)
    SecurityFilterChain api(HttpSecurity http) throws Exception {
        var key = new SecretKeySpec("spring-ultrafast-twin-only-key-123456".getBytes(StandardCharsets.UTF_8), "HmacSHA256");
        return http.securityMatcher("/api/**")
                .csrf(AbstractHttpConfigurer::disable)
                .authorizeHttpRequests(rules -> rules.anyRequest().hasAuthority("SCOPE_read"))
                .oauth2ResourceServer(server -> server.jwt(jwt -> jwt.decoder(NimbusJwtDecoder.withSecretKey(key).build())))
                .build();
    }

    @Bean
    @Order(2)
    SecurityFilterChain site(HttpSecurity http) throws Exception {
        return http.authorizeHttpRequests(rules -> rules.dispatcherTypeMatchers(DispatcherType.ERROR).permitAll()
                    .requestMatchers("/csrf", "/ready").permitAll()
                    .requestMatchers("/admin").hasRole("ADMIN").anyRequest().authenticated())
                .formLogin(form -> form.defaultSuccessUrl("/who"))
                .build();
    }

    @Bean
    InMemoryUserDetailsManager users(BCryptPasswordEncoder encoder) {
        return new InMemoryUserDetailsManager(User.withUsername("alice").password(encoder.encode("fixture-password")).roles("USER").build());
    }

    @Bean
    BCryptPasswordEncoder encoder() { return new BCryptPasswordEncoder(4); }

    @GetMapping("/ready")
    String ready() { return "ready"; }

    @GetMapping("/csrf")
    Map<String, String> csrf(CsrfToken token) {
        return Map.of("token", token.getToken(), "parameterName", token.getParameterName(), "headerName", token.getHeaderName());
    }

    @GetMapping({"/who", "/admin", "/api/who"})
    String who(Authentication auth) { return auth.getName(); }

    @PostMapping("/write")
    String write(Authentication auth) { return auth.getName(); }
}
