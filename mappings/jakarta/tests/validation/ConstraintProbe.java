package fixture;

import jakarta.validation.Valid;
import jakarta.validation.constraints.NotNull;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
import org.springframework.stereotype.Controller;
import org.springframework.validation.BindingResult;
import org.springframework.web.bind.annotation.*;

@SpringBootApplication
public class ConstraintProbe {
    public static void main(String[] args) {
        SpringApplication.run(ConstraintProbe.class, args);
    }
}

class Input {
    @NotNull private String value;
    public Input() {}
    public String getValue() { return value; }
    public void setValue(String value) { this.value = value; }
}

@Controller
class ConstraintController {
    @PostMapping("/check")
    String check(@Valid @ModelAttribute("input") Input input, BindingResult errors) {
        return errors.hasErrors() ? "invalid" : "accepted";
    }
}
