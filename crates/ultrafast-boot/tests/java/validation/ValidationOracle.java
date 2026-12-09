package oracle;

import jakarta.validation.Validation;
import org.hibernate.validator.messageinterpolation.ParameterMessageInterpolator;

public final class ValidationOracle {
    public static String report(Object bean, Class<?>[] groups) {
        try (var factory = Validation.byDefaultProvider().configure()
                .messageInterpolator(new ParameterMessageInterpolator()).buildValidatorFactory()) {
            var violations = factory.getValidator().validate(bean, groups);
            return violations.stream().map(v -> v.getPropertyPath() + "=" + v.getMessage()).sorted()
                    .collect(java.util.stream.Collectors.joining("|", "[", "]"));
        }
    }
}
