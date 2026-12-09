import java.nio.file.*;
import java.time.LocalDate;
import java.util.*;
import org.springframework.context.support.ResourceBundleMessageSource;
import org.springframework.mock.web.*;
import org.springframework.validation.BeanPropertyBindingResult;
import org.springframework.web.context.support.StaticWebApplicationContext;
import org.springframework.web.servlet.support.RequestContext;
import org.thymeleaf.context.WebContext;
import org.thymeleaf.spring6.SpringTemplateEngine;
import org.thymeleaf.spring6.context.webmvc.SpringWebMvcThymeleafRequestContext;
import org.thymeleaf.standard.expression.Fragment;
import org.thymeleaf.templateresolver.FileTemplateResolver;
import org.thymeleaf.web.servlet.JakartaServletWebApplication;

public class Oracle {
    public static class Owner {
        public int getId() { return 7; }
        public String getFirstName() { return "Ada"; }
        public String getLastName() { return "O'Neil"; }
        public String getAddress() { return "1 <Main> & Co."; }
        public String getCity() { return "Paris"; }
        public String getTelephone() { return "1234567890"; }
        public boolean isNew() { return true; }
        public List<Pet> getPets() { return List.of(new Pet()); }
    }
    public static class Pet {
        public int getId() { return 9; }
        public String getName() { return "Milo"; }
        public LocalDate getBirthDate() { return LocalDate.of(2020, 2, 29); }
        public String getType() { return "cat"; }
        public boolean isNew() { return true; }
        public List<Visit> getVisits() { return List.of(new Visit(false)); }
        public String toString() { return getName(); }
    }
    public static class Visit {
        private final boolean fresh;
        Visit(boolean fresh) { this.fresh = fresh; }
        public boolean isNew() { return fresh; }
        public LocalDate getDate() { return LocalDate.of(2024, 2, 29); }
        public String getDescription() { return "Check & care"; }
    }
    public static class Vet {
        public String getFirstName() { return "Sam"; }
        public String getLastName() { return "Lee"; }
        public List<Map<String,String>> getSpecialties() { return List.of(Map.of("name", "surgery")); }
        public int getNrOfSpecialties() { return getSpecialties().size(); }
    }
    public static void main(String[] args) throws Exception {
        Path root = Path.of(args[0]);
        Path output = Path.of(args[1]);
        FileTemplateResolver resolver = new FileTemplateResolver();
        resolver.setPrefix(root.resolve("templates").toAbsolutePath() + "/");
        resolver.setSuffix(".html");
        resolver.setCharacterEncoding("UTF-8");
        SpringTemplateEngine engine = new SpringTemplateEngine();
        engine.setTemplateResolver(resolver);
        ResourceBundleMessageSource messages = new ResourceBundleMessageSource();
        messages.setBasename("messages.messages");
        messages.setDefaultEncoding("UTF-8");
        engine.setTemplateEngineMessageSource(messages);
        MockServletContext servlet = new MockServletContext();
        StaticWebApplicationContext app = new StaticWebApplicationContext();
        app.setServletContext(servlet);
        app.refresh();
        servlet.setAttribute(StaticWebApplicationContext.ROOT_WEB_APPLICATION_CONTEXT_ATTRIBUTE, app);
        MockHttpServletRequest req = new MockHttpServletRequest(servlet, "GET", "/clinic/");
        req.setContextPath("/clinic");
        MockHttpServletResponse res = new MockHttpServletResponse();
        var exchange = JakartaServletWebApplication.buildApplication(servlet).buildExchange(req, res);
        try (var files = Files.walk(root.resolve("templates"))) {
            for (Path file : files.filter(p -> p.toString().endsWith(".html")).sorted().toList()) {
                String name = root.resolve("templates").relativize(file).toString().replaceFirst("\\.html$", "");
                Map<String,Object> model = new HashMap<>();
                model.put("owner", new Owner());
                model.put("pet", new Pet());
                model.put("visit", new Visit(true));
                model.put("types", List.of("dog", "cat"));
                model.put("listOwners", List.of(model.get("owner")));
                model.put("listVets", List.of(new Vet()));
                model.put("currentPage", 2);
                model.put("totalPages", 3);
                model.put("status", 404);
                model.put("message", "<message>");
                model.put("minVisitDate", LocalDate.of(2024, 1, 1));
                model.put("menu", "home");
                model.put("template", Fragment.EMPTY_FRAGMENT);
                model.put("name", "name");
                model.put("label", "Name");
                model.put("type", "text");
                model.put("items", List.of("dog", "cat"));
                if (name.equals("owners/findOwners")) {
                    var errors = new BeanPropertyBindingResult(model.get("owner"), "owner");
                    errors.rejectValue("lastName", "invalid", "Bad surname & punctuation");
                    model.put("org.springframework.validation.BindingResult.owner", errors);
                }
                if (name.contains("fragments/") && !name.equals("fragments/layout")) {
                    String call = name.endsWith("inputField") ? "input('Name','name','text')" : "select('Type','type',${types})";
                    model.put("__harness_fragment", "~{" + name + " :: " + call + "}");
                }
                RequestContext spring = new RequestContext(req, res, servlet, model);
                model.put("thymeleafRequestContext", new SpringWebMvcThymeleafRequestContext(spring, req));
                WebContext context = new WebContext(exchange, Locale.ENGLISH, model);
                String html;
                if (model.containsKey("__harness_fragment")) {
                    // The two form fragment files need a caller with a selection/binding root.
                    var wrapper = new SpringTemplateEngine();
                    wrapper.addTemplateResolver(resolver);
                    var inline = new org.thymeleaf.templateresolver.StringTemplateResolver();
                    inline.setOrder(0);
                    inline.getResolvablePatternSpec().addPattern("<*");
                    wrapper.addTemplateResolver(inline);
                    wrapper.setTemplateEngineMessageSource(messages);
                    html = wrapper.process("<th:block th:object=\"${pet}\"><th:block th:replace=\"" + model.get("__harness_fragment") + "\"></th:block></th:block>", context);
                } else {
                    html = engine.process(name, context);
                }
                Path dest = output.resolve(name + ".html");
                Files.createDirectories(dest.getParent());
                Files.writeString(dest, html);
                System.out.println(name + ": " + Files.size(dest) + " bytes");
            }
        }
        app.close();
    }
}
