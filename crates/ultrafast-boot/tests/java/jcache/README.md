# Translated Boot cache oracle

Build `ultrafast-cli`, then run `python3 crates/ultrafast-boot/tests/java/jcache/run.py` with `JAVA_HOME` set. The same sources run with a real Caffeine JCache provider and with Caffeine core alone. HTTP observes the customizer's startup side effect on its original bean, duplicate rejection, true and false statistics configuration, and cache hit/miss across requests. Absence of a JCache provider must not invoke the customizer (PetClinic's classpath likewise includes Caffeine core and the JCache API, not a provider).

The translated JCache subset supports programmatic mutable configuration and named cache creation on the same cache manager used by Spring proxy advice. It does not expose JVM JMX beans or support arbitrary provider/config files. Existing source diagnostics still reject JCache lifecycle and entry operations not in the registry.
