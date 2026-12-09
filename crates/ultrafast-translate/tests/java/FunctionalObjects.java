class FunctionalObjects {
    interface IntFunc { int apply(int value); }
    interface Bound { String read(); }
    interface Unbound { String read(Counter counter); }
    static class Counter {
        int n;
        Counter(int n) { this.n = n; }
        String read() { return "count=" + n; }
    }
    static int twice(int i) { return i * 2; }
    public static void main(String[] args) {
        int base = 5;
        Counter counter = new Counter(3);
        IntFunc withCapture = x -> x + base + counter.n;
        System.out.println(withCapture.apply(1));
        counter.n++;
        System.out.println(withCapture.apply(1));
        IntFunc ref = FunctionalObjects::twice;
        System.out.println(ref.apply(7));
        Bound bound = counter::read;
        Unbound unbound = Counter::read;
        System.out.println(bound.read());
        System.out.println(unbound.read(new Counter(8)));
        Counter absent = null;
        try { Bound bad = absent::read; }
        catch (NullPointerException e) { System.out.println("null rejected at capture"); }
    }
}
