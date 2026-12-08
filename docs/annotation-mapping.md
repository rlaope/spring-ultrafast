# Spring annotation → spring-ultrafast attribute

Each Spring annotation becomes an attribute macro with the same name in `snake_case`. This
table lists the attributes that exist in the code today. Each row names the crate that
defines the macro and a file in this repository that uses it and that CI builds.

There is no `@Autowired`. Fields are injected by type.

## Container (`ultrafast` root, from `ultrafast-macros`)

| Spring | spring-ultrafast | Notes | Used in |
|---|---|---|---|
| `@Component`, `@Service`, `@Repository`, `@Controller` | `#[component]`, `#[service]`, `#[repository]`, `#[controller]` | On a struct. Fields typed `Arc<T>`, `Arc<dyn Trait>`, `Option<Arc<T>>`, `Vec<Arc<T>>` or `ObjectProvider<T>` are injected; other fields use `Default` or `#[default(expr)]` | [`examples/hello-di`](../examples/hello-di/src/main.rs) |
| `@Configuration` + `@Bean` | `#[configuration]` on the struct and its `impl`, `#[bean]` on methods | A `#[bean]` method takes `&self` (or nothing) plus injected `Arc<D>` parameters and returns `T`, `Arc<T>`, `Arc<dyn Trait>` or `Result<_, E>`. `#[bean("name", provides(dyn Trait))]` names the bean and exposes it as a trait | [`examples/tx-demo`](../examples/tx-demo/src/lib.rs) |
| `@SpringBootApplication` / `@ComponentScan` | `#[application]` | Scans the crate's module tree at compile time and checks the bean graph (missing, ambiguous, cyclic → `compile_error!`) | every example |
| `SpringApplication.run(App.class, args)` | `ultrafast::context::run::<App>().await` | Builds the `Environment` from args, env vars and `application*.yml`, refreshes, waits for SIGINT/SIGTERM, closes | [`examples/hello-web`](../examples/hello-web/src/main.rs) |
| `new AnnotationConfigApplicationContext(App.class)` | `ApplicationContext::builder().application::<App>().refresh()` (or `.refresh_async().await`) | | [`examples/hello-di`](../examples/hello-di/src/main.rs) |
| `@Primary`, `@Fallback`, `@Lazy`, `@Scope("prototype")`, `@Qualifier("x")`, `@DependsOn("x")`, `@Order(n)`, `@Priority(n)` | `#[primary]`, `#[fallback]`, `#[lazy]`, `#[scope("prototype")]`, `#[qualifier("x")]`, `#[depends_on("x")]`, `#[order(n)]`, `#[priority(n)]` | Helper attributes next to the stereotype | `crates/ultrafast-context/tests` |
| `@PostConstruct`, `@PreDestroy` | `#[post_construct]`, `#[pre_destroy]` | Inside the bean's `#[component]`/`#[service]` `impl`; sync or `async` | [`examples/hello-di`](../examples/hello-di/src/main.rs) |
| `@Value("${key:default}")` | `#[value("${key:default}")]` | On a field or a `#[bean]` parameter; `T`, `Option<T>`, `Vec<T>` with conversion | [`examples/hello-config`](../examples/hello-config/src/main.rs) |
| `@Profile("dev")`, `@Profile("!dev")` | `#[profile("dev")]`, `#[profile("!dev")]` | Also `&`, `\|`, parentheses | [`examples/hello-config`](../examples/hello-config/src/main.rs) |
| `@ConfigurationProperties(prefix = "app")` | `#[configuration_properties(prefix = "app")]` | Binding through serde with relaxed names | [`examples/hello-config`](../examples/hello-config/src/main.rs) |
| `@EventListener` | `#[event_listener]` | On a method in a `#[component] impl`; sync or `async`, ordered with `#[order]` | [`examples/hello-config`](../examples/hello-config/src/main.rs) |

## Web MVC (`ultrafast::webmvc`, from `ultrafast-web-macros`)

| Spring | spring-ultrafast | Used in |
|---|---|---|
| `@RestController`, `@Controller` | `#[rest_controller]`, `#[controller]` on the struct **and** on its `impl` | [`examples/hello-web`](../examples/hello-web/src/main.rs), [`apps/petclinic`](../apps/petclinic/src/controller.rs) |
| `@RequestMapping`, `@GetMapping`, `@PostMapping`, `@PutMapping`, `@DeleteMapping`, `@PatchMapping` | `#[request_mapping(..)]`, `#[get_mapping(..)]`, `#[post_mapping]`, `#[put_mapping]`, `#[delete_mapping]`, `#[patch_mapping]` | [`examples/hello-web`](../examples/hello-web/src/main.rs) |
| `@PathVariable`, `@RequestParam(defaultValue = ..)`, `@RequestHeader`, `@CookieValue`, `@RequestBody`, `@Valid` | `#[path_variable]`, `#[request_param(default_value = "..")]`, `#[request_header("X-Id")]`, `#[cookie_value(..)]`, `#[request_body]`, `#[valid]` (the `validator` crate) | [`examples/hello-web`](../examples/hello-web/src/main.rs) |
| `@ResponseStatus`, `@ResponseBody` | `#[response_status(CREATED)]`, `#[response_body]` | `crates/ultrafast-webmvc/tests/dispatcher_tests.rs`, [`apps/petclinic`](../apps/petclinic/src/controller.rs) |
| `@ExceptionHandler`, `@ControllerAdvice`, `@RestControllerAdvice` | `#[exception_handler]`, `#[controller_advice]`, `#[rest_controller_advice]` | [`examples/hello-web`](../examples/hello-web/src/main.rs) |
| `WebMvcConfigurer`, `HandlerInterceptor` | a bean with `provides(dyn WebMvcConfigurer)`; trait `HandlerInterceptor` | [`examples/hello-web`](../examples/hello-web/src/main.rs) |

WebFlux has its own `#[rest_controller]` and mapping attributes in `ultrafast::webflux`.
Handlers there return futures and `Stream`s, SSE included. See [`examples/reactive`](../examples/reactive).

## AOP, transactions, caching, scheduling

| Spring | spring-ultrafast | Notes | Used in |
|---|---|---|---|
| `@Transactional(propagation = .., isolation = .., readOnly = true, rollbackFor = ..)` | `#[transactional(propagation = "REQUIRES_NEW", isolation = "SERIALIZABLE", read_only, timeout = 5, rollback_for(ErrType), no_rollback_for(ErrType), transaction_manager = "name")]` (`ultrafast::tx`) | Only on `async fn` (or an `impl` block of them). The manager is a bean that `provides(dyn PlatformTransactionManager)`. Every `Err` rolls back by default, and so does a panic | [`examples/tx-demo`](../examples/tx-demo/src/lib.rs) |
| `@Aspect` with `@Before`/`@AfterReturning`/`@AfterThrowing`/`@After`/`@Around`/`@Pointcut` | `#[aspect]` on the struct and `impl`; `#[before("pc")]`, `#[after_returning("pc")]`, `#[after_throwing("pc")]`, `#[after("pc")]`, `#[around("pc")]`, `#[pointcut("expr")]` (`ultrafast::aop`) | Woven into `#[advised]` items of the same crate at compile time; `#[tag(name)]` declares a custom annotation | `crates/ultrafast-aop/tests` |
| `@Cacheable`, `@CachePut`, `@CacheEvict` | `#[cacheable("books", key = "#isbn")]`, `#[cache_put(..)]`, `#[cache_evict(..)]` (`ultrafast::context_support`) | Keys and conditions are SpEL (`ultrafast-expression`); moka backend | `crates/ultrafast-context-support/tests` |
| `@EnableScheduling` + `@Scheduled(fixedRate = 1000)` | `#[scheduling]` on the `impl`, `#[scheduled(fixed_rate_ms = 1000)]` (also `fixed_delay_ms`, `initial_delay_ms`, `cron`) | | `crates/ultrafast-context-support/tests` |
| `@Async` | `#[async_method]` | No `&self`: use `self: Arc<Self>` or a free function | `crates/ultrafast-context-support/tests` |

## Messaging, WebSocket, JMS

| Spring | spring-ultrafast | Used in |
|---|---|---|
| `@Controller` with `@MessageMapping`, `@SendTo`, `@SendToUser`, `@SubscribeMapping`, `@Payload`, `@DestinationVariable`, `@Header` | `#[message_controller]`, `#[message_mapping(..)]`, `#[send_to(..)]`, `#[send_to_user(..)]`, `#[subscribe_mapping(..)]`, `#[payload]`, `#[destination_variable]`, `#[header]` (`ultrafast::messaging`) | [`examples/chat`](../examples/chat/src/main.rs) |
| `registry.addHandler(handler, "/echo")` | `#[websocket("/echo")]` (`ultrafast::websocket`) | [`examples/chat`](../examples/chat/src/main.rs) |
| `@JmsListener(destination = "q")` | `#[jms_listeners]` on the struct and `impl`, `#[jms_listener(destination = "q", concurrency = "1-4")]` (`ultrafast::jms`) | `crates/ultrafast-jms/tests` |

## Not available yet

- `@Entity`, Spring Data repositories (`spring-orm`): the `ultrafast-orm` crate is a skeleton.
- `@SpringBootTest`, `MockMvc`, `@MockBean` (`spring-test`): the `ultrafast-test` crate is a
  skeleton. Tests dispatch requests in-process today through
  `ultrafast::webmvc::build_dispatcher`.
- `ultrafast new` (a project generator like start.spring.io) and `ultrafast migrate` (Java to
  Rust converter) do not exist yet.
