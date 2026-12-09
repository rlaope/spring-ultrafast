import org.springframework.util.Assert;

public class SpringAssertProbe {
    public static void main(String[] args) {
        Assert.notNull(new Object(), "unused");
        Assert.state(true, "unused");
        try { Assert.notNull(null, "missing \uD800\u00E9"); }
        catch (IllegalArgumentException e) { System.out.println(e.getMessage()); }
        try { Assert.state(false, "why"); }
        catch (IllegalStateException e) { System.out.println(e.getMessage()); }
        try { Assert.state(false, (String) null); }
        catch (IllegalStateException e) { System.out.println(e.getMessage() == null); }
        try { Assert.notNull(null, (String) null); }
        catch (IllegalArgumentException e) { System.out.println(e.getMessage() == null); }
    }
}
