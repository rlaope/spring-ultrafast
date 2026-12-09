import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import jakarta.servlet.http.HttpServletRequest;
import jakarta.servlet.http.HttpServletResponse;
import java.io.IOException;
import org.springframework.web.filter.OncePerRequestFilter;

public final class ServletHostProbe extends OncePerRequestFilter {
    static final ServletException SENTINEL = new ServletException("kept on the heap");

    @Override
    protected boolean shouldNotFilter(HttpServletRequest request) {
        return "skip".equals(request.getHeader("X-Mode"));
    }

    @Override
    protected void doFilterInternal(HttpServletRequest request, HttpServletResponse response,
                                    FilterChain chain) throws ServletException, IOException {
        System.out.println(request.getHeader("x-pRoBe"));
        System.out.println(request.getHeader("X-Missing") == null);
        String mode = request.getHeader("X-Mode");
        if ("blocked".equals(mode)) {
            response.setStatus(403);
            return;
        }
        if ("throw".equals(mode)) {
            throw SENTINEL;
        }
        response.setStatus(202);
        chain.doFilter(request, response);
        System.out.println(response.getStatus());
        response.setStatus(201);
    }

    public static void main(String[] args) {
        // The native and JVM drivers provide the transport and the terminal servlet.
    }
}
