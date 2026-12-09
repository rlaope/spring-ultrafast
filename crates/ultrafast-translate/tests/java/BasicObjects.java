class BasicObjects {
    interface Named { default String label() { return "named"; } }
    static class Parent {
        int number = 5;
        Parent() { System.out.println(value()); }
        int value() { return number; }
    }
    static class Child extends Parent implements Named {
        static int level = 2;
        static { level += 8; }
        int number = 9;
        Child() { this(10); }
        Child(int x) { super(); number += x; }
        @Override int value() { return number; }
        @Override public String toString() { return label() + ":" + number; }
    }
    public static void main(String[] args) {
        Child child = new Child();
        Parent asParent = child;
        Named named = child;
        Object other = new Child(0);
        System.out.println(asParent.value());
        System.out.println(asParent.number);
        System.out.println(child.number);
        System.out.println(named.label());
        System.out.println(child == asParent);
        System.out.println(asParent.equals(other));
        System.out.println(other instanceof Named);
        System.out.println("value=" + child);
        System.out.println(Child.level);
    }
}
