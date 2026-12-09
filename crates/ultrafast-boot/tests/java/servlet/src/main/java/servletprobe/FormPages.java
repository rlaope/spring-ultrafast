package servletprobe;

import java.time.LocalDate;
import jakarta.validation.Valid;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.Size;
import org.springframework.format.annotation.DateTimeFormat;
import org.springframework.stereotype.Controller;
import org.springframework.ui.Model;
import org.springframework.validation.BindingResult;
import org.springframework.web.bind.WebDataBinder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.InitBinder;
import org.springframework.web.bind.annotation.ModelAttribute;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.servlet.mvc.support.RedirectAttributes;

@Controller
class FormPages {
    @InitBinder("editInput")
    void init(WebDataBinder binder) { binder.setAllowedFields("title", "date"); }

    @GetMapping("/model/form")
    String edit(@ModelAttribute EditInput input, Model model) {
        input.setTitle("seed");
        model.addAttribute("label", "Edit");
        return "form";
    }

    @PostMapping("/model/form")
    String save(@ModelAttribute @Valid EditInput input, BindingResult errors, Model model,
                RedirectAttributes redirect) {
        model.addAttribute("label", "Edit");
        if (errors.hasErrors()) return "form";
        redirect.addFlashAttribute("notice", input.getDate());
        return "redirect:/model/notice?once=yes";
    }

    @GetMapping("/model/notice")
    String notice() { return "notice"; }
}

class EditInput {
    @NotBlank(message = "Title is required")
    @Size(max = 5, message = "Title is long")
    private String title;
    @DateTimeFormat(iso = DateTimeFormat.ISO.DATE)
    private LocalDate date;
    private String secret = "kept";
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public LocalDate getDate() { return date; }
    public void setDate(LocalDate date) { this.date = date; }
    public String getSecret() { return secret; }
    public void setSecret(String secret) { this.secret = secret; }
}
