package golden;

import com.fasterxml.jackson.annotation.JsonTypeInfo;
import com.fasterxml.jackson.annotation.JsonTypeName;
import static com.fasterxml.jackson.annotation.JsonTypeInfo.As.WRAPPER_OBJECT;
import static com.fasterxml.jackson.annotation.JsonTypeInfo.Id.NAME;

@JsonTypeName("visible")
@JsonTypeInfo(use = NAME, include = WRAPPER_OBJECT, visible = true)
record Visible(String body) {}

public class UnsupportedGolden {
    public static void main(String[] args) {}
}
