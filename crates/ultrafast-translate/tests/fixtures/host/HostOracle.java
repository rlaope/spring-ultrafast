public class HostOracle {
    public static void main(String[] args) throws Exception {
        HostProbe.main(args);
        System.out.println(Bean.class.getAnnotation(Component.class).value());
        System.out.println(Component.class.isAnnotationPresent(Marker.class));
        var field = Bean.class.getDeclaredField("dependency");
        System.out.println(java.lang.reflect.Modifier.isFinal(field.getModifiers()));
        var method = Bean.class.getDeclaredMethod("passthrough", Dependency.class);
        var parameter = method.getParameters()[0];
        System.out.println(parameter.getName());
        System.out.println(parameter.getAnnotation(Inject.class).key());
        System.out.println(java.lang.reflect.Modifier.isFinal(parameter.getModifiers()));
        System.out.println(method.getTypeParameters()[0].getBounds()[0].getTypeName());
        var external = oracle.Library.class.getDeclaredMethod("echo", Number.class);
        System.out.println(external.getParameters()[0].getName());
        System.out.println(external.getAnnotation(oracle.Library.External.class).numbers()[1]);
        System.out.println(external.getAnnotation(oracle.Library.External.class).type().getName());
        Store repository = new ConcreteStore();
        System.out.println(HostProbe.storeResult(repository));
        System.out.println(repository.find(17));
        Bean bean = new Bean(new Dependency());
        try { bean.tx(8); } catch (RuntimeException ex) {
            System.out.println(bean.observed);
            System.out.println(ex == bean.failure);
        }
    }
}
