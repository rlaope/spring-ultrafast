public class ClassProbe {
    static class A {}
    static class B extends A {}
    interface Marker {}
    static class WithMarker extends B implements Marker {}

    public static void main(String[] args) {
        Object value = new WithMarker();
        Class<?> token = value.getClass();
        System.out.println(token == WithMarker.class);
        System.out.println(A.class.isAssignableFrom(token));
        System.out.println(Marker.class.isAssignableFrom(token));
        System.out.println(token.isAssignableFrom(A.class));
        System.out.println(A[].class.isAssignableFrom(B[].class));
        System.out.println(Object.class.isAssignableFrom(int[].class));
        System.out.println(!Object[].class.isAssignableFrom(int[].class));
        System.out.println(int.class.isAssignableFrom(int.class));
        System.out.println(token.getName());
        System.out.println(token.getName() == token.getName());
        System.out.println(token.toString());
        System.out.println((Object) Marker.class);
        System.out.println((Object) int.class);
        System.out.println(token.getSimpleName());
        System.out.println(B[][].class.getName());
        System.out.println(B[][].class.getSimpleName());
        System.out.println(int.class.getSimpleName());
        try { token.isAssignableFrom(null); } catch (NullPointerException e) { System.out.println("null class"); }
        Object absent = null;
        try { absent.getClass(); } catch (NullPointerException e) { System.out.println("null receiver"); }
        ClassLoader loader = ClassLoader.getSystemClassLoader();
        System.out.println(loader != null);
        System.out.println(loader == ClassLoader.getSystemClassLoader());
        System.out.println(loader.getClass().getName());
        System.out.println(ClassLoader.class.isAssignableFrom(loader.getClass()));
    }
}
