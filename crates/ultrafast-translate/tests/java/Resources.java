class Resources {
    static class Sample implements AutoCloseable {
        String name;
        Sample(String n) { name = n; System.out.println("open " + n); }
        public void close() { System.out.println("close " + name); throw new IllegalStateException(); }
    }
    static void first() throws Exception {
        try (Sample left = new Sample("left"); Sample right = new Sample("right")) {
            throw new Exception();
        }
    }
    public static void main(String[] args) {
        try { first(); }
        catch (Exception e) {
            System.out.println(e.getSuppressed().length);
            System.out.println(e.getSuppressed()[0] instanceof IllegalStateException);
        }
        try (Sample empty = null) { System.out.println("null resource"); }
        finally { System.out.println("cleanup complete"); }
    }
}
