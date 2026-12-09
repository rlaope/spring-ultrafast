# Spring Data JPA compatibility gaps

The target remains an unchanged Spring Boot application with a one-line plugin swap. The native JPQL planner is not yet wired to Java repository code generation. It returns source-locatable errors for unsupported grammar; the Java build must propagate those errors and must not fall back to passing JPQL to a database.

| Port | Assertion not yet covered |
|---|---|
| `JpqlQueryTransformerTests#removesOrderByFromCountQuery` (inherited from `AbstractQueryTransformerTests`) | The native port checks equivalent PostgreSQL SQL and bindings for the two JPQL cases, not Spring's raw JPQL text formatting. Kotlin/other parser lanes are not asserted. |

`JOIN FETCH` hydration, implicit association traversal, join tables, constructor DTOs, subqueries, bulk JPQL, typed collection parameters, and custom functions are not implemented by the first JPQL stage. Grouped or aggregate projections require an explicit count query for paging. PostgreSQL is the only JPQL SQL emitter in this stage.
