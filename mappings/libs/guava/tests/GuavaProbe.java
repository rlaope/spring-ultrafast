import com.google.common.base.MoreObjects;
import com.google.common.base.Preconditions;
import com.google.common.base.Strings;
import com.google.common.primitives.Ints;

public class GuavaProbe {
    static class Message {
        int calls;
        @Override public String toString() { calls++; return "message"; }
    }

    public static void main(String[] args) {
        String nil = null;
        String empty = "";
        String ordinary = "ordinary";
        System.out.println(Strings.isNullOrEmpty(nil));
        System.out.println(Strings.isNullOrEmpty(empty));
        System.out.println(Strings.isNullOrEmpty(" "));
        System.out.println(Strings.nullToEmpty(nil) == empty);
        System.out.println(Strings.nullToEmpty(ordinary) == ordinary);
        System.out.println(Strings.emptyToNull(empty) == null);
        System.out.println(Strings.emptyToNull(ordinary) == ordinary);
        System.out.println(Strings.repeat("🐱", 2));
        System.out.println(Strings.repeat(ordinary, 1) == ordinary);
        System.out.println(Strings.repeat(ordinary, 0) == empty);
        try {
            Strings.repeat(ordinary, -4);
        } catch (IllegalArgumentException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        try {
            Strings.repeat("abc", 2147483647);
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        System.out.println(Strings.commonPrefix("a😃", "a😄"));
        System.out.println(Strings.commonSuffix("\ud800\udc00z", "\ud801\udc00z"));
        System.out.println(MoreObjects.firstNonNull(nil, ordinary) == ordinary);
        try {
            MoreObjects.firstNonNull(nil, nil);
        } catch (NullPointerException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        Message message = new Message();
        Preconditions.checkArgument(true, message);
        System.out.println(message.calls);
        try {
            Preconditions.checkArgument(false, message);
        } catch (IllegalArgumentException e) {
            System.out.println(((Throwable) e).getMessage() + ":" + message.calls);
        }
        try {
            Preconditions.checkState(false, (Object) null);
        } catch (IllegalStateException e) {
            System.out.println(((Throwable) e).getMessage());
        }
        System.out.println(Preconditions.checkNotNull(ordinary) == ordinary);
        try {
            Preconditions.checkNotNull(nil);
        } catch (NullPointerException e) {
            System.out.println(((Throwable) e).getMessage() == null);
        }
        System.out.println(Ints.saturatedCast(2147483648L));
        System.out.println(Ints.saturatedCast(-2147483649L));
        System.out.println(Ints.checkedCast(-9L));
        try {
            Ints.checkedCast(2147483648L);
        } catch (IllegalArgumentException e) {
            System.out.println(((Throwable) e).getMessage());
        }
    }
}
