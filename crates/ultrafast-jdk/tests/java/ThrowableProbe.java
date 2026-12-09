import java.io.IOException;
import java.text.ParseException;
import java.util.NoSuchElementException;

public class ThrowableProbe {
    static class Localized extends RuntimeException {
        Localized() { super("underlying"); }
        public String getLocalizedMessage() { return "localized"; }
    }

    static class Cause extends RuntimeException {
        public String toString() {
            System.out.println("render cause");
            return "cause 😀";
        }
    }

    static void parts(Throwable value, Throwable expectedCause) {
        System.out.println(value.toString());
        System.out.println(value.getCause() == expectedCause);
    }

    static void runtimeConstructors() {
        String message = "missing state 😀";
        Throwable state = new IllegalStateException(message);
        System.out.println(state.getMessage() == message);
        parts(state, null);
        parts(new IllegalStateException((String) null), null);
        Throwable cause = new Cause();
        parts(new IllegalStateException(cause), cause);
        parts(new IllegalStateException((Throwable) null), null);
        parts(new IllegalStateException(message, cause), cause);
        Throwable unsupported = new UnsupportedOperationException(message);
        System.out.println(unsupported instanceof UnsupportedOperationException);
        System.out.println(unsupported instanceof RuntimeException);
        parts(unsupported, null);
        parts(new UnsupportedOperationException(cause), cause);
        parts(new UnsupportedOperationException(null, cause), cause);
        parts(new RuntimeException(message, cause), cause);
        parts(new IllegalArgumentException(message, null), null);
        RuntimeException throwing = new IllegalStateException(message, cause);
        try {
            throw throwing;
        } catch (IllegalStateException caught) {
            System.out.println(caught == throwing);
        }
    }

    public static void main(String[] args) throws Exception {
        runtimeConstructors();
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
