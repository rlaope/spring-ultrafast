# Spring Boot Actuator compatibility gaps

The `spring-boot-actuator` ledger uses Spring Boot 4.2.0's
`module/spring-boot-actuator/src/test` denominator. The environment-backed info
ports exercise `/actuator/info` with the upstream property names, values and
result assertions.

Boot 4.2.0's `HealthEndpointTests`, `HealthEndpointWebExtensionTests` and
`SimpleStatusAggregatorTests` live in the separate `spring-boot-health` module.
`ultrafast-actuator`'s native health and readiness tests remain executable, but
are not counted against the `spring-boot-actuator` denominator. That is a
coverage boundary, not an exclusion of health from the compatibility goal.
