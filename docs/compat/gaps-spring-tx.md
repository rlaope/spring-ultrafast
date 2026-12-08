# spring-tx — behaviour gaps found while porting

The main run picks these up: each line is a Spring spring-tx test whose behaviour ultrafast-tx does not implement (or implements differently), so it was not ported.

- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#crossClassInterfaceMethodLevelOnJdkProxy` — `@Transactional` on interface methods applies to the implementing class — missing API (`#[transactional]` cannot annotate trait methods; only `async fn`s and `impl` blocks)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#crossClassInterfaceOnJdkProxy` — class-level `@Transactional` on an interface applies to the implementation — missing API (`#[transactional]` on traits)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withCommitOnCheckedException` — a checked exception commits by default — ultrafast rolls back on every `Err` unless a `no_rollback_for` rule matches (Rust has no checked/unchecked split)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withCompletableFutureCheckedException` — a future failing with a checked exception commits — ultrafast rolls back on every `Err` by default
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withFluxFailure` — reactive `Flux` error rolls back via `ReactiveTransactionManager` — missing API (no reactive transaction manager / streams)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withFluxRollback` — cancelling a `Flux` rolls back — missing API (no reactive transaction manager / streams)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withFluxSuccess` — `Flux` completion commits — missing API (no reactive transaction manager / streams)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withInterface` — `@Transactional` on an interface (incl. a default method) — missing API (`#[transactional]` on traits)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withMonoFailure` — `Mono` error rolls back via `ReactiveTransactionManager` — missing API (no reactive transaction manager)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withMonoRollback` — cancelling a `Mono` rolls back — missing API (no reactive transaction manager)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withMonoSuccess` — `Mono` completion commits — missing API (no reactive transaction manager)
- `org.springframework.transaction.annotation.AnnotationTransactionInterceptorTests#withVavrTryCheckedException` — a Vavr `Try.failure(checked)` commits — ultrafast rolls back on every `Err` by default
- `org.springframework.transaction.interceptor.TransactionInterceptorTests#determineTransactionManagerWithEmptyQualifierAndDefaultName` — an empty qualifier falls back to the default manager bean name — ultrafast treats `""` as a bean name and fails with `NoSuchBeanDefinitionException`
- `org.springframework.transaction.interceptor.TransactionInterceptorTests#determineTransactionManagerWithQualifierAndDefault` — a qualifier wins over the interceptor's own manager — ultrafast's task-scoped `with_transaction_manager` override always wins, qualifier or not
