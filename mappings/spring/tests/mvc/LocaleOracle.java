import java.util.List;
import java.util.Locale;
import org.springframework.mock.web.MockHttpServletRequest;
import org.springframework.mock.web.MockHttpServletResponse;
import org.springframework.mock.web.MockHttpSession;
import org.springframework.web.servlet.DispatcherServlet;
import org.springframework.web.servlet.HandlerInterceptor;
import org.springframework.web.servlet.LocaleResolver;
import org.springframework.web.servlet.config.annotation.InterceptorRegistry;
import org.springframework.web.servlet.i18n.SessionLocaleResolver;

public final class LocaleOracle {
    private static final class Registry extends InterceptorRegistry {
        List<HandlerInterceptor> handlers() {
            return getInterceptors().stream().map(HandlerInterceptor.class::cast).toList();
        }
    }

    private static MockHttpSession request(LocaleResolver resolver, List<HandlerInterceptor> handlers,
            MockHttpSession session, String locale, String lang) throws Exception {
        MockHttpServletRequest request = new MockHttpServletRequest("GET", "/");
        request.setPreferredLocales(List.of(Locale.JAPAN));
        request.setAttribute(DispatcherServlet.LOCALE_RESOLVER_ATTRIBUTE, resolver);
        request.setSession(session);
        if (locale != null) request.addParameter("locale", locale);
        if (lang != null) request.addParameter("lang", lang);
        var response = new MockHttpServletResponse();
        try {
            for (var interceptor : handlers) {
                if (!interceptor.preHandle(request, response, new Object())) throw new AssertionError("short circuit");
            }
            response.setLocale(resolver.resolveLocale(request));
            var saved = request.getSession(false) != null
                && request.getSession(false).getAttribute(SessionLocaleResolver.LOCALE_SESSION_ATTRIBUTE_NAME) != null;
            System.out.println(response.getHeader("Content-Language") + ":" + saved);
        } catch (IllegalArgumentException invalid) {
            System.out.println(invalid.getMessage());
        }
        return (MockHttpSession) request.getSession(false);
    }

    public static void main(String[] args) throws Exception {
        LocaleProbe probe = new LocaleProbe();
        Registry registry = new Registry();
        probe.addInterceptors(registry);
        var handlers = registry.handlers();
        var resolver = probe.resolver(true);
        var session = request(resolver, handlers, null, null, null);
        session = request(resolver, handlers, session, null, "de");
        request(resolver, handlers, null, null, null);
        request(resolver, handlers, session, null, null);
        request(resolver, handlers, session, "it", "fr-CA");
        request(resolver, handlers, session, null, null);
        request(resolver, handlers, session, "pt br", null);
        request(resolver, handlers, session, null, "fr_CA");
        request(resolver, handlers, session, null, "bad!");
        request(resolver, handlers, session, null, null);
        request(resolver, handlers, session, null, "");
        request(resolver, handlers, session, null, null);
        request(probe.resolver(false), handlers, null, null, null);
    }
}
