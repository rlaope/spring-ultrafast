import org.springframework.util.StringUtils;

public class SpringTextProbe {
    public static void main(String[] args) {
        String[] inputs = {
            null, "", " \t\r\n\f", "\u000b\u001c\u001d\u001e\u001f",
            "\u1680\u2000\u2006\u2008\u200a\u2028\u2029\u205f\u3000",
            "\u00a0", "\u0085", "\u2007", "\u202f", "\u180e", "\u200b",
            "\ud83d\ude00", "  hello  "
        };
        for (int i = 0; i < inputs.length; i++) {
            System.out.println(StringUtils.hasText(inputs[i]));
        }
    }
}
