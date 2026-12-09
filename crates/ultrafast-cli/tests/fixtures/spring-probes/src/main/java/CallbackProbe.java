class CallbackProbe {
    static void register(org.springframework.aot.hint.RuntimeHints hints) {
        hints.reflection().registerType(CallbackProbe.class, builder -> builder.withJavaSerialization(true));
    }
}
