import lombok.extern.slf4j.Slf4j;
import org.slf4j.Logger;
import org.slf4j.LoggerFactory;

@Slf4j
public class LoggingProbe {
    public static void main(String[] args) {
        Logger byName = LoggerFactory.getLogger("LoggingProbe");
        System.out.println(log == byName);
        System.out.println(LoggerFactory.getLogger(LoggingProbe.class) == byName);
        System.out.println(log.getName());
        System.out.println(log.getName() == log.getName());
        String prefix = "na";
        String fresh = prefix + "med";
        System.out.println(LoggerFactory.getLogger(fresh).getName() == fresh);
        String parent = "sample.";
        String sibling = parent + "parent";
        LoggerFactory.getLogger(sibling + "$child");
        System.out.println(LoggerFactory.getLogger(sibling).getName() == sibling);
        System.out.println(log.isTraceEnabled());
        System.out.println(log.isDebugEnabled());
        System.out.println(log.isInfoEnabled());
        System.out.println(log.isWarnEnabled());
        System.out.println(log.isErrorEnabled());
        log.trace("hidden trace");
        log.debug("hidden debug");
        log.info("starting café");
        log.warn("literal {} is not interpolation");
        log.error("multiple\nlines");
        log.info((String) null);
        LogbackProbe.run();
    }
}
