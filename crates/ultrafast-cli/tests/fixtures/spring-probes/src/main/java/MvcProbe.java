@org.springframework.stereotype.Controller
class MvcProbe {
    @org.springframework.web.bind.annotation.GetMapping("/")
    public String show(org.springframework.ui.Model model) { model.addAttribute("key", "value"); return "view"; }
}
