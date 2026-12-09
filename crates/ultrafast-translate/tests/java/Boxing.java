class Boxing {
    static int widen(Integer n) { return n; }
    static Object store(int n) { return n; }
    public static void main(String[] args) {
        Integer a = 127;
        Integer b = 127;
        Integer c = 128;
        Integer d = 128;
        Boolean yes = true;
        Character song = '\u266b';
        System.out.println(a == b);
        System.out.println(c == d);
        System.out.println(c.equals(d));
        System.out.println(widen(a));
        System.out.println(store(5));
        System.out.println((boolean) yes);
        System.out.println((char) song);
        try { System.out.println(widen(null)); }
        catch (NullPointerException expected) { System.out.println("unbox null"); }
    }
}
