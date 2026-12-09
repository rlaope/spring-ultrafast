import java.text.ParseException;
import java.util.Locale;
import org.springframework.format.Formatter;

public final class FormatterProbe implements Formatter<Pick> {
    private final Pick stored;

    public FormatterProbe(Pick stored) {
        this.stored = stored;
    }

    @Override
    public Pick parse(String text, Locale locale) throws ParseException {
        if (text.equals(stored.getName())) {
            return stored;
        }
        throw new ParseException("not found: " + text, 0);
    }

    @Override
    public String print(Pick value, Locale locale) {
        return locale.toString() + ":" + value.getName();
    }

    public static Locale frenchCanadian() {
        return new Locale("fr", "CA");
    }

    public static void main(String[] args) {}
}

final class Pick {
    private final String name;

    Pick(String name) {
        this.name = name;
    }

    public String getName() {
        return name;
    }
}

final class ChoiceForm {
    private Pick choice;

    public Pick getChoice() {
        return choice;
    }

    public void setChoice(Pick choice) {
        this.choice = choice;
    }
}
