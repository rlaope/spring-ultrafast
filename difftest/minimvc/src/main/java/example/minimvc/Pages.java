package example.minimvc;

import jakarta.validation.Valid;
import org.springframework.stereotype.Controller;
import org.springframework.ui.Model;
import org.springframework.ui.ModelMap;
import org.springframework.validation.BindingResult;
import org.springframework.web.bind.WebDataBinder;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.InitBinder;
import org.springframework.web.bind.annotation.ModelAttribute;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.PostMapping;
import org.springframework.web.servlet.ModelAndView;
import org.springframework.web.servlet.mvc.support.RedirectAttributes;

@Controller
public class Pages {
    private final EntryService service;
    private final String prefix;

    Pages(EntryService service, String prefix) {
        this.service = service;
        this.prefix = prefix;
    }

    @InitBinder("entryForm")
    void initialize(WebDataBinder binder) { binder.setAllowedFields("name", "date"); }

    @GetMapping("/entries/{id}")
    ModelAndView details(@PathVariable("id") long id, ModelMap model) {
        model.addAttribute("entry", service.entry(id));
        model.addAttribute("prefix", prefix);
        return new ModelAndView("entry", model);
    }

    @GetMapping("/entries/{id}/edit")
    String form(@PathVariable("id") long id, @ModelAttribute EntryForm entryForm, Model model) {
        entryForm.setName(service.entry(id).getName());
        model.addAttribute("id", id);
        return "edit";
    }

    @PostMapping("/entries/{id}/edit")
    String save(@PathVariable("id") long id, @Valid @ModelAttribute EntryForm entryForm,
                BindingResult errors, Model model, RedirectAttributes redirect) {
        model.addAttribute("id", id);
        if (errors.hasErrors()) return "edit";
        service.store(id, entryForm.getName(), false);
        redirect.addFlashAttribute("notice", entryForm.getDate());
        return "redirect:/entries/" + id;
    }
}
