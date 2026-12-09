package servletprobe;

import java.time.LocalDate;
import jakarta.validation.Valid;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.Size;
import jakarta.validation.constraints.Pattern;
import org.springframework.format.annotation.DateTimeFormat;
import org.springframework.stereotype.Controller;
import org.springframework.ui.Model;
import org.springframework.validation.BindingResult;
import org.springframework.validation.Errors;
import org.springframework.validation.Validator;
import org.springframework.web.bind.WebDataBinder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.InitBinder;
import org.springframework.web.bind.annotation.ModelAttribute;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.bind.annotation.RequestParam;
import org.springframework.web.servlet.mvc.support.RedirectAttributes;

@Controller
class FormPages {
    @InitBinder("editInput")
    void init(WebDataBinder binder) { binder.setAllowedFields("title", "date", "phone"); }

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

    @GetMapping("/model/route/{ownerId}")
    String route(@RequestParam String title, RedirectAttributes redirect) {
        redirect.addAttribute("page", 1).addAttribute("title", title).addAttribute("omitted", null);
        return "redirect:/model/{ownerId}/target?kind=route#result";
    }

    @GetMapping("/model/override/{ownerId}")
    String override(@RequestParam String target, RedirectAttributes redirect) {
        redirect.addAttribute("ownerId", target);
        return "redirect:/model/{ownerId}/target";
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
    @Pattern(regexp = "\\d{10}")
    private String phone;
    private String secret = "kept";
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
    public LocalDate getDate() { return date; }
    public void setDate(LocalDate date) { this.date = date; }
    public String getPhone() { return phone; }
    public void setPhone(String phone) { this.phone = phone; }
    public String getSecret() { return secret; }
    public void setSecret(String secret) { this.secret = secret; }
}

@Controller
class CustomFormPages {
    @InitBinder("customInput")
    void init(WebDataBinder binder) { binder.setValidator(new TitleCheck()); }

    @PostMapping("/model/custom")
    String save(@ModelAttribute @Valid CustomInput input, BindingResult errors, Model model) {
        model.addAttribute("label", errors.hasErrors() ? "rejected" : "accepted");
        return "custom";
    }
}

class CustomInput {
    @NotBlank private String title;
    public String getTitle() { return title; }
    public void setTitle(String title) { this.title = title; }
}

class TitleCheck implements Validator {
    @Override public boolean supports(Class<?> clazz) { return CustomInput.class.isAssignableFrom(clazz); }

    @Override public void validate(Object target, Errors errors) {
        CustomInput input = (CustomInput) target;
        if ("taken".equals(input.getTitle())) {
            errors.rejectValue("title", "used");
        }
        if ("blocked".equals(input.getTitle())) {
            errors.rejectValue("title", "blocked", "Not allowed");
        }
    }
}
