public class NestedObjects {
    int distance;
    NestedObjects(int distance) { this.distance = distance; }

    class Inner {
        int distance;
        Inner(int n) { this.distance = n; }
        int result() { return this.distance + NestedObjects.this.distance; }
    }

    interface Query { int query(); }

    Query local(int start) {
        int value = start * 2;
        class Local implements Query {
            public int query() { return value + distance; }
        }
        return new Local();
    }

    Query anonymous(int extra) {
        return new Query() {
            public int query() { return distance + extra; }
        };
    }

    public static void main(String[] args) {
        NestedObjects outer = new NestedObjects(10);
        Inner a = outer.new Inner(5);
        Query b = outer.local(3);
        Query c = outer.anonymous(2);
        System.out.println(a.result());
        System.out.println(b.query());
        outer.distance = 40;
        System.out.println(c.query());
        System.out.println(b.query());
        outer = null;
        try { outer.new Inner(1); }
        catch (NullPointerException expected) { System.out.println("missing outer"); }
    }
}
