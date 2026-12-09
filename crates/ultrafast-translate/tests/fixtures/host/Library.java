package oracle;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

public class Library<T extends Number> {
    @Retention(RetentionPolicy.RUNTIME)
    public @interface External {
        int[] numbers() default {2, 3};
        Class<?> type() default String.class;
    }

    @External
    public T echo(T input) { return input; }
}
