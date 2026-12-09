import ch.qos.logback.classic.Level;
import ch.qos.logback.classic.Logger;
import org.slf4j.LoggerFactory;

class LogbackProbe {
    static void run() {
        Logger root = (Logger) LoggerFactory.getLogger("ROOT");
        Logger parent = (Logger) LoggerFactory.getLogger("sample");
        Logger child = (Logger) LoggerFactory.getLogger("sample.child");
        System.out.println(root == LoggerFactory.getLogger("root"));
        System.out.println(root.getLevel() == Level.INFO);
        System.out.println(child.getLevel() == null);
        parent.setLevel(Level.WARN);
        System.out.println(child.getEffectiveLevel() == Level.WARN);
        child.info("hidden inherited message");
        child.warn("visible inherited message");
        child.setLevel(Level.DEBUG);
        System.out.println(child.isDebugEnabled());
        child.debug("visible child override");
        child.setLevel(null);
        System.out.println(child.getEffectiveLevel() == Level.WARN);
        System.out.println(child.isInfoEnabled());
        try {
            root.setLevel(null);
        } catch (IllegalArgumentException e) {
            System.out.println("null root level rejected");
        }
    }
}
