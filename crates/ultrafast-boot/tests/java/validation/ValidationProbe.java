import jakarta.validation.Valid;
import jakarta.validation.constraints.NotBlank;
import jakarta.validation.constraints.NotNull;
import jakarta.validation.constraints.Pattern;
import jakarta.validation.constraints.Size;
import oracle.ValidationOracle;

public class ValidationProbe {
    interface Strict {}
    interface Stricter extends Strict {}

    static class Parent {
        @NotBlank String inherited;
        Parent(String inherited) { this.inherited = inherited; }
    }

    static class Child {
        @NotBlank String name;
        @Size(min = 2, max = 3, message = "length {min}..{max}") String label;
        Child(String name, String label) { this.name = name; this.label = label; }
    }

    static class Form extends Parent {
        @Valid Child first;
        @Valid Child second;
        @NotNull(groups = Strict.class, message = "strict value is required") Object required;
        @Pattern(regexp = "\\d{10}") String telephone;
        Form(String inherited, Child child, String telephone) {
            super(inherited);
            this.first = child;
            this.second = child;
            this.telephone = telephone;
        }
    }

    public static void main(String[] args) {
        var bad = new Form("\u2003", new Child("", "x"), "123456789\u0660");
        System.out.println(ValidationOracle.report(bad, new Class<?>[0]));
        System.out.println(ValidationOracle.report(bad, new Class<?>[]{Strict.class}));
        System.out.println(ValidationOracle.report(bad, new Class<?>[]{Stricter.class}));
        var valid = new Form("\u00a0", new Child("ok", "😀"), "1234567890");
        System.out.println(ValidationOracle.report(valid, new Class<?>[0]));
        System.out.println(ValidationOracle.report(new Form("", null, null), new Class<?>[0]));
    }
}
