import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import java.io.IOException;
import org.springframework.http.HttpMethod;
import org.springframework.security.authentication.AbstractAuthenticationToken;
import org.springframework.security.config.annotation.web.builders.HttpSecurity;
import org.springframework.security.config.annotation.web.configuration.WebSecurityCustomizer;
import org.springframework.security.config.annotation.web.configurers.AbstractHttpConfigurer;
import org.springframework.security.config.http.SessionCreationPolicy;
import org.springframework.security.core.context.SecurityContextHolder;
import org.springframework.security.web.SecurityFilterChain;
import org.springframework.security.web.authentication.UsernamePasswordAuthenticationFilter;
import org.springframework.web.filter.OncePerRequestFilter;

public final class DslHostProbe {
    public static WebSecurityCustomizer customizer() {
        return web -> web.ignoring().requestMatchers(HttpMethod.POST, "/users", "/users/login");
    }

    public static SecurityFilterChain chain(HttpSecurity http) throws Exception {
        http.csrf(AbstractHttpConfigurer::disable);
        http.formLogin(AbstractHttpConfigurer::disable);
        http.logout(AbstractHttpConfigurer::disable);
        http.sessionManagement(session -> session.sessionCreationPolicy(SessionCreationPolicy.STATELESS));
        http.exceptionHandling(errors -> errors
                .authenticationEntryPoint((request, response, problem) -> {
                    System.out.println(problem.getMessage());
                    response.setStatus(401);
                })
                .accessDeniedHandler((request, response, problem) -> {
                    System.out.println(problem.getMessage());
                    response.setStatus(403);
                }));
        http.addFilterBefore(new HeaderFilter(), UsernamePasswordAuthenticationFilter.class);
        http.authorizeHttpRequests(requests -> requests
                .requestMatchers(HttpMethod.GET, "/profiles/*", "/articles/**").permitAll()
                .requestMatchers(HttpMethod.GET, "/denied").denyAll()
                .anyRequest().authenticated());
        return http.build();
    }

    static final class HeaderFilter extends OncePerRequestFilter {
        protected void doFilterInternal(HttpServletRequest request, HttpServletResponse response,
                                        FilterChain downstream) throws ServletException, IOException {
            if ("fixture-ok".equals(request.getHeader("X-Fixture"))) {
                SecurityContextHolder.getContext().setAuthentication(new FixtureToken());
            }
            downstream.doFilter(request, response);
        }
    }

    static final class FixtureToken extends AbstractAuthenticationToken {
        FixtureToken() { super((java.util.Collection<org.springframework.security.core.GrantedAuthority>) null); setAuthenticated(true); }
        public Object getPrincipal() { return "principal"; }
        public Object getCredentials() { return null; }
    }

    public static void main(String[] args) { }
}
