package servletprobe;

import org.springframework.stereotype.Controller;
import org.springframework.ui.Model;
import org.springframework.ui.ModelMap;
import org.springframework.web.bind.annotation.GetMapping;
import org.springframework.web.bind.annotation.PathVariable;
import org.springframework.web.bind.annotation.RequestMapping;
import org.springframework.web.servlet.ModelAndView;

@Controller
class ViewPages {
    private final ViewState state = new ViewState();

    @GetMapping("/model/map")
    ModelAndView map(ModelMap model) {
        model.addAttribute("state", state);
        return new ModelAndView("live", model);
    }

    @GetMapping("/model/name")
    String name(Model model) {
        model.addAttribute("state", state);
        return "live";
    }
}

class ViewState {
    private int reads;

    public int getReads() { return ++reads; }
}

@Controller
@RequestMapping(path = {"/display/{id}", "/show/{id}"})
class ConventionPages {
    @GetMapping("/detail")
    ModelAndView detail(@PathVariable int id) {
        return new ModelAndView("convention").addObject(new URLValue(id));
    }
}

class URLValue {
    private final int id;
    URLValue(int id) { this.id = id; }
    public int getId() { return id; }
}
