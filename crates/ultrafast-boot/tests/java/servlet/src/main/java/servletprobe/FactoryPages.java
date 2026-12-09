package servletprobe;

import java.text.ParseException;
import java.time.LocalDate;
import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import org.springframework.format.Formatter;
import org.springframework.format.annotation.DateTimeFormat;
import org.springframework.stereotype.Component;
import org.springframework.stereotype.Controller;
import org.springframework.validation.BindingResult;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.ModelAttribute;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;

class Choice {
    private final String code;
    Choice(String code) { this.code = code; }
    public String getCode() { return this.code; }
    public String toString() { return this.code; }
}

@Component
class ChoiceFormatter implements Formatter<Choice> {
    public String print(Choice choice, Locale locale) { return choice.getCode(); }
    public Choice parse(String text, Locale locale) throws ParseException {
        if (!"alpha".equals(text) && !"beta".equals(text)) throw new ParseException("unknown choice", 0);
        return new Choice(text);
    }
}

class DraftName {
    private String title;
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
}

class Draft extends DraftName {
    @DateTimeFormat(pattern = "yyyy-MM-dd")
    private LocalDate date;
    private Choice choice;
    public LocalDate getDate() { return date; }
    public void setDate(LocalDate date) { this.date = date; }
    public Choice getChoice() { return choice; }
    public void setChoice(Choice choice) { this.choice = choice; }
}

@Controller
class FactoryPages {
    @ModelAttribute("draft")
    public Draft draft(@PathVariable(name="id", required=false) Integer id, Map<String, Object> model) {
        Draft draft = new Draft();
        draft.setTitle(id == null ? "new" : "seed-" + id);
        draft.setChoice(new Choice("beta"));
        List<Choice> values = new ArrayList<>();
        values.add(new Choice("alpha"));
        values.add(new Choice("beta"));
        model.put("options", values);
        return draft;
    }

    @GetMapping({"/draft", "/draft/{id}"})
    String form() { return "draft"; }

    @PostMapping({"/draft", "/draft/{id}"})
    String submit(Draft draft, BindingResult errors) { return "draft"; }
}
