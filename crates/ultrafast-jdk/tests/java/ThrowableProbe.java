import java.io.IOException;
import java.text.ParseException;
import java.util.NoSuchElementException;

public class ThrowableProbe {
    static class Localized extends RuntimeException {
        Localized() { super("underlying"); }
        public String getLocalizedMessage() { return "localized"; }
    }

    public static void main(String[] args) throws Exception {
        Throwable root = new RuntimeException("test 😀");
        Throwable nested = new IllegalArgumentException(root);
        Throwable other = new RuntimeException(nested);
        System.out.println(root.getMessage());
        System.out.println(root.getLocalizedMessage());
        System.out.println(nested.getMessage());
        System.out.println(nested.getCause() == root);
        System.out.println(other.getCause() == nested);
        Throwable blank = new IllegalArgumentException((Throwable) null);
        System.out.println(blank.getMessage() == null && blank.getCause() == null);
        System.out.println(new IllegalArgumentException("bad").getMessage());
        Throwable localized = new Localized();
        System.out.println(localized.toString());
        System.out.println(new RuntimeException(localized).getMessage());
        Throwable parse = new ParseException("parse", -7);
        System.out.println(parse.getMessage());
        System.out.println(((ParseException) parse).getErrorOffset());
        Throwable access = new IllegalAccessError("access");
        System.out.println(access instanceof Error);
        System.out.println(access.toString());
        Throwable io = new IOException("io");
        System.out.println(io instanceof Exception);
        System.out.println(io.getMessage());
        Throwable absent = new NoSuchElementException();
        System.out.println(absent.getMessage() == null);
        System.out.println(absent.toString());
        try { int x = args.length; System.out.println(7 / x); }
        catch (ArithmeticException e) { Throwable thrown = e; System.out.println(thrown.getMessage()); }
        try { System.out.println(args[1]); }
        catch (ArrayIndexOutOfBoundsException e) { Throwable thrown = e; System.out.println(thrown.getMessage()); }
    }
}
