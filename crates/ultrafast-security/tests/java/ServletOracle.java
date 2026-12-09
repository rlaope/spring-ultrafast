import jakarta.servlet.FilterChain;
import jakarta.servlet.ServletException;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.mock.web.MockHttpServletResponse;

public class ServletOracle {
    public static void main(String[] args) throws Exception {
        ServletHostProbe filter = new ServletHostProbe();
        FilterChain end = (request, response) -> {
            MockHttpServletResponse http = (MockHttpServletResponse) response;
            System.out.println("terminal=" + http.getStatus());
            http.setStatus(204);
        };
        for (String mode : new String[]{"open", "blocked", "skip", "throw", "open"}) {
            System.out.println(mode);
            MockHttpServletRequest request = new MockHttpServletRequest();
            request.addHeader("X-Probe", "first");
            request.addHeader("X-Probe", "second");
            request.addHeader("X-Mode", mode);
            MockHttpServletResponse response = new MockHttpServletResponse();
            try {
                filter.doFilter(request, response, (req, res) -> filter.doFilter(req, res, end));
                System.out.println("status=" + response.getStatus());
            }
            catch (ServletException ex) {
                System.out.println(ex == ServletHostProbe.SENTINEL);
                System.out.println(ex.getMessage());
            }
        }
    }
}
