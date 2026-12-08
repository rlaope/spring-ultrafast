# `spring-orm` compatibility gaps

Reference: Spring Framework `v7.0.11`, `spring-orm/src/test/java`. This is a PostgreSQL, SQL-first mapper with explicitly joined transaction scope, not a JPA provider. See [the ledger](../../compat/mapping/spring-orm.toml) for upstream test identities.

## Deliberate API differences

- Entities are owned Rust values. `#[entity]` generates row mapping; `#[repository_trait]` generates CRUD and translates a subset of Spring Data names into SQL. There is no `EntityManager`, JPQL, persistence context, identity map, write-behind flush, dirty checking, or automatic cascade. `save` explicitly writes the mapped row. PetClinic explicitly compares stored owner/pet values and saves its children in the existing transaction.
- `#[one_to_many]` and `#[many_to_one]` initialize empty/default relation slots. Applications explicitly await a relationship fetch in a chosen transaction, or use a batched fetch for collections. There are no lazy proxies, implicit I/O on access, or Open EntityManager in View.
- No JVM reflection, classpath scan, Hibernate/EclipseLink/JTA integration, persistence-unit XML configuration, proxy serialization, or provider extension points. Mapping identifiers are simple lowercase PostgreSQL names; single-column primary keys only.
- Derived queries support equality, starting-with, conjunctions, and a single sort column. `#[query]` takes static SQL and uses the JDBC named-parameter parser; it is not JPQL. Declared and derived query results use the canonical wrapper names, such as `Result<Page<T>, DataAccessError>`. Only derived queries and generated find-all support paging.
- Using the same cloned datasource allows repositories to join the same task-local transaction. Rust types own query results and a pool owns released connections; there is no JPA `close()` dispatch or provider mock to count. Direct SQL calls may autocommit outside a transaction.

## Partial ports

`ported` means the applicable storage, SQL, or transaction assertions run against PostgreSQL. It does not mean the Jakarta or Hibernate assertions passed. Each omission below refers to the source method at the pinned tag.

| Upstream test | Omitted assertion or changed mechanism |
| --- | --- |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#bogusQuery` | Asserts PostgreSQL bad SQL and rollback; no JPQL parser or provider-specific deferred execution path. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#instantiateAndSaveWithSharedEmProxy` | Immediate SQL is visible to JDBC in the same transaction; there is no shared JPA proxy or explicit flush step. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#lazyLoading` | Tests all three isolation levels in sequence and driver-license retrieval after transaction completion by explicit fetch, not `getReference`, context `clear`, identity comparison of managed objects, implicit cascade, or lazy field access. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#multipleResults` | The JDBC-written row is visible to the mapped query; does not assert that the shared manager is a Java proxy. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#queryNoPersons` | Empty list and `EmptyResult` replace JPQL plus Java `NoResultException`. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#queryNoPersonsNotTransactional` | Same empty-list and single-result outcomes outside the transaction, with no application-managed Java EntityManager or `NoResultException` object. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#queryNoPersonsShared` | Two repository handles share transactional visibility; empty-list/empty-single behavior is tested without JPQL `FlushModeType.AUTO` or Jakarta exception classes. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#queryNoPersonsSharedNotTransactional` | No consumed query proxy or second-call `closed` error; each call executes a new statement, which returns an empty list or `EmptyResult`. No flush-mode setting. |
| `org.springframework.orm.jpa.ApplicationManagedEntityManagerIntegrationTests#commitOccurs` | Explicit transaction instead of `joinTransaction`, and immediate SQL instead of flush; checks durable row and key. |
| `org.springframework.orm.jpa.ApplicationManagedEntityManagerIntegrationTests#instantiateAndSave` | Application creates its own repository; no JPA `joinTransaction` or flush of queued entities. |
| `org.springframework.orm.jpa.ApplicationManagedEntityManagerIntegrationTests#reuseInNewTransaction` | Reuses the repository and checks rollback, commit, and deletion; no `contains`, explicit join, or EntityTransaction active state before and after join. |
| `org.springframework.orm.jpa.ApplicationManagedEntityManagerIntegrationTests#rollbackOccurs` | Checks absence of the rolled-back key and row; no JPA explicit join or flush. |
| `org.springframework.orm.jpa.ContainerManagedEntityManagerIntegrationTests#commitOccurs` | Counts through the repository before/after commit and from a detached observer. No container-managed JPA context, JPQL/native query proxy, or JPA flush. |
| `org.springframework.orm.jpa.ContainerManagedEntityManagerIntegrationTests#reuseInNewTransaction` | Reuses the same repository across rollback/commit and tests real row visibility; no JPA `contains` on a transient object, proxy-driven transaction enlistment, or flush. |
| `org.springframework.orm.jpa.ContainerManagedEntityManagerIntegrationTests#rollbackOccurs` | Counts through the repository before/after rollback and from a detached observer; no container-managed context or JPA flush. |
| `org.springframework.orm.jpa.EntityManagerFactoryUtilsTests#convertJpaPersistenceException` | Tests empty and nonunique results plus database integrity violation. Does not translate provider `EntityNotFoundException`, `OptimisticLockException`, `TransactionRequiredException` or an unknown `PersistenceException`, or assert exact Java exception classes. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionCommit` | Asserts callback result identity, resource binding/cleanup, and commit; immediate SQL replaces the provider flush, and no exact JPA `close` invocation is asserted. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionCommitWithRollbackException` | Reproduces actual commit failure via deferred PostgreSQL uniqueness; no Java `RollbackException` cause class, exact flush, or manager-close mock verification. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionRollback` | Callback message, task-local cleanup, and actual rollback are tested; no provider close/rollback mock call. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionRollbackWithAlreadyRolledBack` | Issues actual database rollback early and checks original error and resource reuse. Does not verify the JPA manager close or prohibit a second SQL `ROLLBACK`. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionRollbackOnly` | Same rollback-only flag and database outcome; no JPA flush or manager close. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#participatingTransactionWithCommit` | Checks one shared connection and durable commit; no exact Java flush/commit/close call counts. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#participatingTransactionWithRollback` | Checks shared connection rollback-only state and discarded rows; no provider setRollbackOnly/rollback/close mock calls. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#participatingTransactionWithRollbackOnly` | Checks rollback-only propagation and `UnexpectedRollback`; omits JPA commit's `TransactionSystemException`/`RollbackException` pairing and manager flush/close. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#participatingTransactionWithRequiresNew` | Two transaction-bound PostgreSQL connections and independent inner commit; no exact provider begin/flush/close mock counts. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#propagationSupportsAndRequiresNew` | Distinguishes the nontransactional outer scope, real inner commit, and original callback value; no JPA flush or close. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#propagationSupportsAndRequiresNewAndEarlyAccess` | Early repository access does **not** bind a handle in `SUPPORTS`; checks the independent inner transaction and restoration of outer synchronization, not the upstream early-bound EntityManager or two Java closes. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionCommitWithPropagationSupports` | Checks synchronization without a transaction, original result, and autocommitted SQL; no flush or close of a lazily allocated EntityManager. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionRollbackWithPropagationSupports` | Checks synchronization without a transaction and no rollback of the already-autocommitted SQL; no Java flush or manager close. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionTimeout` | Checks PostgreSQL operation timeout and rollback rather than a mock JPA `setTimeout(1000)` call and manager close. |
| `org.springframework.orm.jpa.SharedEntityManagerCreatorTests#deferredQueryWithUpdate` | Real named SQL update and row outcome; no deferred Java Query unwrap/identity or target close interaction. |
| `org.springframework.orm.jpa.SharedEntityManagerCreatorTests#deferredQueryWithSingleResult` | Real single-row named query; no Java Query unwrap/identity or target close interaction. |
| `org.springframework.orm.jpa.SharedEntityManagerCreatorTests#deferredQueryWithResultList` | Actual mapped result list with a named parameter; no Java Query unwrap/identity or target close interaction. |
| `org.springframework.orm.jpa.SharedEntityManagerCreatorTests#deferredStoredProcedureQueryWithIndexedParameters` | A real PostgreSQL positional `CALL` maps OUT/INOUT results and excludes IN. No JPA registration, Java exception on invalid output read, target close, or no-more-interactions mock; `c` is uppercased by the fixture. |
| `org.springframework.orm.jpa.SharedEntityManagerCreatorTests#deferredStoredProcedureQueryWithNamedParameters` | Real reordered named `CALL` maps OUT/INOUT results and excludes IN. No JPA registration, Java exception on invalid output read, target close, or no-more-interactions mock; `c` is uppercased by the fixture. |
| `org.springframework.orm.jpa.hibernate.HibernateEntityManagerFactoryIntegrationTests#readOnly` | Checks both normal and read-only transaction flags at task and database levels, not Hibernate Session default-read-only or AUTO/MANUAL flush modes. |
| `org.springframework.orm.jpa.hibernate.HibernateNativeEntityManagerFactoryIntegrationTests#sharedSession` | Two typed repository handles see JDBC writes in both transactions, but no native Hibernate Session, post-load ApplicationContext injection, or comparison between provider APIs. |
| `org.springframework.orm.jpa.hibernate.HibernateNativeEntityManagerFactoryIntegrationTests#statelessSession` | Checks fresh rows and visibility of JDBC writes in both transactions; no Hibernate stateless/shared Session comparison. |

## Unported upstream methods not marked not-applicable

| Upstream test | Gap |
| --- | --- |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#jdbcTx1_1` | Delegates to `jdbcTx2`, whose Rust port exercises rollback on two successive scopes. No separate counted clone. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#jdbcTx1_2` | Delegates to `jdbcTx2`; not counted again. |
| `org.springframework.orm.jpa.AbstractContainerEntityManagerFactoryIntegrationTests#jdbcTx1_3` | Delegates to `jdbcTx2`; not counted again. |
| `org.springframework.orm.jpa.ApplicationManagedEntityManagerIntegrationTests#stateClean` | Same database assertion as the counted `AbstractContainerEntityManagerFactoryIntegrationTests#stateClean`; not counted again. |
| `org.springframework.orm.jpa.ContainerManagedEntityManagerIntegrationTests#instantiateAndSave` | Same portable insert-and-count assertion as the counted shared-manager case; no separate JPA container variant. |
| `org.springframework.orm.jpa.JpaTransactionManagerTests#transactionWithRequiresNewInAfterCompletion` | No async transaction callback from synchronous `afterCompletion`; independent `REQUIRES_NEW` during a transaction is tested separately. |
| `org.springframework.orm.jpa.SharedEntityManagerCreatorTests#deferredQueryWithResultStream` | No ORM-owned cursor/stream API or deferred JPA query proxy lifecycle. |