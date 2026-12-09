class Monitors {
    static class Shared {
        int count;
        synchronized int increment() {
            synchronized (this) { return ++count; }
        }
        static synchronized int classMonitor() {
            synchronized (Shared.class) { return 7; }
        }
    }
    public static void main(String[] args) {
        Shared object = new Shared();
        synchronized (object) { System.out.println(object.increment()); }
        try { synchronized (object) { throw new IllegalStateException(); } }
        catch (IllegalStateException expected) { System.out.println(object.increment()); }
        Shared missing = null;
        try { synchronized (missing) { System.out.println("not reached"); } }
        catch (NullPointerException expected) { System.out.println("null monitor"); }
        System.out.println(Shared.classMonitor());
        System.out.println(Shared.class == Shared.class);
    }
}
