import oracle.Library;
import java.lang.annotation.Retention;
import static java.lang.annotation.RetentionPolicy.RUNTIME;

@Retention(RUNTIME)
@interface Marker { }

@Retention(RUNTIME)
@Marker
@interface Component { String value() default "component"; }

@Retention(RUNTIME)
@interface Inject { String key() default "bean"; }

@Retention(RUNTIME)
@interface Tx { }

@Retention(RUNTIME)
@interface RepoTx { }

@Retention(java.lang.annotation.RetentionPolicy.CLASS)
@interface ClassOnly { }

@Retention(java.lang.annotation.RetentionPolicy.SOURCE)
@interface SourceOnly { }

class Dependency {
    String word() { return "injected"; }
}

interface Calculator { int calculate(int offset); }
record Measurement(int value) { }

@Component
@ClassOnly
@SourceOnly
class Bean implements Calculator {
    static int count = 7;
    final Dependency dependency;
    private int value = 3;
    Bean(Dependency dependency) { this.dependency = dependency; }
    private int result(int offset) { return value + offset; }
    public int calculate(int offset) { return result(offset); }
    public <T extends Dependency> T passthrough(@Inject final T item) { return item; }
    String label() { return dependency.word(); }
    RuntimeException failure = new RuntimeException();
    void fail() { throw failure; }
    int observed;
    @Tx void tx(int n) { observed = n; throw failure; }
    static int exercise() {
        Bean bean = new OverridingBean(new Dependency());
        bean.value = 5;
        Calculator calculator = bean;
        count = calculator.calculate(2) + bean.result(2) + new Measurement(4).value();
        System.out.println(bean.label());
        try { bean.fail(); } catch (RuntimeException ex) {
            System.out.println(ex == bean.failure);
        }
        return count;
    }
}

class OverridingBean extends Bean {
    OverridingBean(Dependency dependency) { super(dependency); }
    @Override public int calculate(int offset) { return super.calculate(offset) * 3; }
}

interface Store {
    @RepoTx int find(int key);
    default int findPlusTwo(int key) { return find(key) + 2; }
}
class ConcreteStore implements Store {
    public int find(int key) { return key * 3; }
}

public class HostProbe {
    static int storeResult(Store store) { return store.findPlusTwo(11); }
    public static void main(String[] args) { System.out.println(Bean.exercise()); }
}
