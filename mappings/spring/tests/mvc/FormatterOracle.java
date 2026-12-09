import java.text.ParseException;
import java.util.Locale;
import org.springframework.beans.MutablePropertyValues;
import org.springframework.context.i18n.LocaleContextHolder;
import org.springframework.format.support.FormattingConversionService;
import org.springframework.validation.DataBinder;

public final class FormatterOracle {
    public static void main(String[] args) {
        Pick stored = new Pick("cat");
        FormattingConversionService service = new FormattingConversionService();
        service.addFormatter(new FormatterProbe(stored));
        for (Locale locale : new Locale[] { Locale.ENGLISH, Locale.CANADA_FRENCH }) {
            LocaleContextHolder.setLocale(locale);
            for (String input : new String[] { "cat", "", "\u2003", "dog", " cat " }) {
                ChoiceForm form = new ChoiceForm();
                DataBinder binder = new DataBinder(form);
                binder.setConversionService(service);
                binder.bind(new MutablePropertyValues().add("choice", input));
                var result = binder.getBindingResult();
                var error = result.getFieldError("choice");
                if (error != null) {
                    Throwable cause = error.unwrap(org.springframework.beans.TypeMismatchException.class);
                    while (!(cause instanceof ParseException)) {
                        cause = cause.getCause();
                    }
                    System.out.println(error.getCode() + ":" + error.getRejectedValue() + ":" + cause.getMessage());
                } else {
                    System.out.println((stored == form.getChoice()) + ":" + result.getFieldValue("choice"));
                }
            }
        }
        LocaleContextHolder.resetLocaleContext();
    }
}
