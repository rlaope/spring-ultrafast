# Spring translation acceptance probes

These are the unchanged `BootProbe`, `MvcProbe`, `TxProbe` and `CallbackProbe`
reproductions from the Spring mapping handoff. Run them with the real Spring
Framework 7.0.11 and Spring Boot 4.2.0 compile classpath:

```sh
ultrafast build --java crates/ultrafast-cli/tests/fixtures/spring-probes \
  --classpath "$SPRING_CLASSPATH_FILE" --check-only --report spring-probes.json
```

`SPRING_CLASSPATH_FILE` contains the ordered JVM classpath, not an archive
listing. There must be no attribution errors or `UF0002` diagnostics. A
`UF0001` still means the named runtime symbol is not linked; the probes do not
claim an unmapped Spring API or a working Spring server.
