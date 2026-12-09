import java.util.Locale;
import org.springframework.web.servlet.HandlerInterceptor;
import org.springframework.web.servlet.LocaleResolver;
import org.springframework.web.servlet.config.annotation.InterceptorRegistry;
import org.springframework.web.servlet.config.annotation.WebMvcConfigurer;
import org.springframework.web.servlet.i18n.LocaleChangeInterceptor;
import org.springframework.web.servlet.i18n.SessionLocaleResolver;

public final class LocaleProbe implements WebMvcConfigurer {
    public LocaleResolver resolver(boolean useDefault) {
        SessionLocaleResolver resolver = new SessionLocaleResolver();
        if (useDefault) {
            resolver.setDefaultLocale(Locale.ENGLISH);
        }
        return resolver;
    }

    @Override
    public void addInterceptors(InterceptorRegistry registry) {
        HandlerInterceptor first = new LocaleChangeInterceptor();
        registry.addInterceptor(first);
        LocaleChangeInterceptor second = new LocaleChangeInterceptor();
        second.setParamName("lang");
        registry.addInterceptor(second);
    }

    public static void main(String[] args) {}
}
