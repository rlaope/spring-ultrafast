import java.util.concurrent.atomic.AtomicInteger;

public class AtomicProbe {
    public static void main(String[] args) {
        AtomicInteger a = new AtomicInteger();
        AtomicInteger b = new AtomicInteger(2147483647);
        System.out.println(a.get());
        System.out.println(b.incrementAndGet());
        System.out.println(b.getAndAdd(-1));
        System.out.println(b.get());
        System.out.println(b.addAndGet(1));
        System.out.println(a.compareAndSet(1, 2));
        System.out.println(a.get());
        System.out.println(a.compareAndSet(0, -2));
        System.out.println(a.getAndSet(14));
        AtomicInteger alias = a;
        alias.set(-2147483648);
        System.out.println(a.toString());
        Object erased = a;
        System.out.println(erased.toString());
        System.out.println(a == alias);
        System.out.println(erased.equals(new AtomicInteger(-2147483648)));
        try { AtomicInteger absent = null; absent.get(); }
        catch (NullPointerException error) { System.out.println("null receiver"); }
    }
}
