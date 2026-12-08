# ultrafast-benches

Criterion micro benchmarks for spring-ultrafast. This is its own package with an empty
`[workspace]` table: it is **not** a member of the root workspace, so `cargo build`/`test`/`clippy`
at the repo root never compile it and criterion stays out of the root `Cargo.lock`. It depends on
the `crates/*` libraries by path and uses only their public APIs. `benches/Cargo.lock` is committed.

## Run

```sh
cd benches
CARGO_TARGET_DIR=target cargo bench                 # full run, minutes
CARGO_TARGET_DIR=target cargo bench -- --quick      # fast smoke run (what CI-style checks use)
CARGO_TARGET_DIR=target cargo bench --bench spel    # one bench file
CARGO_TARGET_DIR=target cargo bench --bench path_pattern -- 'matches/var'   # filter by name
```

`CARGO_TARGET_DIR=target` keeps the build output in `benches/target/` (git-ignored) instead of the
shared root `target/`. Delete it when done: `rm -rf benches/target`. Criterion writes reports to
`target/criterion/` (HTML under `report/index.html`).

Lint and format (from the repo root):

```sh
cargo fmt --manifest-path benches/Cargo.toml --check
CARGO_TARGET_DIR=benches/target cargo clippy --manifest-path benches/Cargo.toml --all-targets -- -D warnings
```

## What each bench measures

| File | Measures |
| --- | --- |
| `bean_lookup` | `ApplicationContext::get_bean::<T>()` (by type), `get_bean_named` (by name) and `contains_bean`, in contexts of 1, 100 and 1000 registered singletons. |
| `context_refresh` | `ApplicationContextBuilder::refresh()` with 50 and 500 independent singleton beans, registered programmatically with `register_bean` (no `#[component]` scan). Context teardown is not timed (criterion drops batch outputs after measuring). |
| `path_pattern` | `PathPattern::matches` for literal, `{var}`, two vars, `{*rest}`, `**` and `{id:regex}` patterns; a literal miss; `match_and_extract`; a linear scan over a table of 10/100/1000 patterns; pattern and path parsing. |
| `dispatch` | `ultrafast_webmvc::Dispatcher::dispatch` with no socket and no hyper: a text GET, a JSON GET with a path variable, a JSON POST body, a 404, and a GET with 10/100/500 other routes registered. Routes are registered programmatically with hand-written handlers. |
| `spel` | SpEL parse only, evaluate a parsed expression, and parse + evaluate per call, for a simple arithmetic, a ternary with a method call, and a select/project expression; plus a constant-folded literal. |
| `json_codec` | `JsonCodec` encode and decode through `ultrafast_web::codec::{write_value, read_value}` for an order with 1, 20 and 500 lines (throughput reported in bytes), and decode through `HttpMessageCodecs`. |
| `transactional` | `#[transactional]` methods (REQUIRED, read-only, `Result` ok and err, a nested REQUIRED that joins, REQUIRES_NEW) against an un-annotated async method, using a no-op in-memory `TransactionManagerSpi`. No database. |

## Caveats

- These are micro benchmarks of single operations inside one process. They are not application-level
  or end-to-end numbers: no network, no TLS, no real database, no allocator or thread contention
  from a loaded server.
- Run on a developer machine with no CPU isolation, frequency pinning or quiet system. Expect noise
  between runs and between machines; `--quick` uses fewer samples and a shorter time budget than
  a full run, so its intervals are wider still. Compare two runs only on the same machine,
  back to back, and treat differences of a few percent as noise.
- Criterion's own statistics (confidence intervals, outlier classification, change detection against
  a previous run in `target/criterion`) are only as good as the machine they ran on.
- Numbers are not comparable with JVM / Spring benchmarks (JMH): different runtime, warm-up model,
  GC, data and workload shapes. This repo does not publish numbers and nothing here should be read
  as a claim about relative speed.
- Several measurements include harness cost that is not the thing under test:
  - `dispatch` drives each request through `Runtime::block_on` on a current-thread tokio runtime
    and builds the `Request` inside the timed closure.
  - `transactional` wraps every call, including the un-annotated baseline, in
    `with_transaction_manager` + `block_on`, so the baseline is the floor of that harness. The
    difference between a `#[transactional]` bench and the baseline is the best estimate of the
    interceptor cost with a no-op manager; a real manager adds its own begin/commit work.
  - `context_refresh` builds the bean registrations in unmeasured setup; only `refresh()` is timed.
- `context_refresh` and `bean_lookup` register beans programmatically, so they do not measure the
  `inventory`-based component scan that `#[component]`/`#[application]` apps use. The beans have no
  injection edges, so dependency resolution cost is not covered.
- `dispatch` uses hand-written `HandlerMethod`s, not the `#[rest_controller]` macros; handler bodies
  are trivial. Route-table scaling is only the registered-routes-before-the-target case.
- `spel` evaluates against variables in an `EvaluationContext`; there is no reflection-style bean
  property access, and Spring's compiled-expression mode has no equivalent here.
- `black_box` is applied to inputs and outputs, but the optimizer may still remove or hoist work
  that this crate cannot see through; read results with that in mind.
