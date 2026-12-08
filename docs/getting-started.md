# Create an Ultrafast application

Install the CLI with Rust 1.88 or later, then generate and test a starter:

```sh
cargo install --locked --git https://github.com/rlaope/spring-ultrafast.git ultrafast-cli
ultrafast new hello-app
cd hello-app
cargo test
cargo run
```

In another terminal, run `curl --fail http://127.0.0.1:8080/hello`. The response is `Hello from Ultrafast!`. Press Ctrl+C in the server terminal to stop it.

`ultrafast new` creates a directory named after the package in the current directory. Use 1–64 characters, starting with a lowercase ASCII letter, followed by lowercase ASCII letters, digits, hyphens, or underscores. Rust keywords and other reserved names are rejected. The command will not overwrite or populate an existing path, even an empty directory.

The generated package is its own Cargo workspace. It depends on the Ultrafast facade at a pinned Git revision, so it can be moved or built without the Ultrafast checkout. The first build fetches that revision and the required crates. Commit the generated `Cargo.lock` after the first build to preserve the resolved dependency versions.

## Add facade features

The starter always enables `context` and `webmvc` for the application context and hello controller. Add other named features with `--deps`:

```sh
ultrafast new inventory-app --deps web,jdbc,tx
ultrafast new --help
```

`--help` lists the available names. Selecting `jdbc` or `tx` makes those APIs available; it does not start or configure a database. The hello test does not need one.

For development against a local Ultrafast checkout, pass the path to its **facade crate**, not to the workspace root:

```sh
ultrafast new local-app --deps web,jdbc,tx \
  --ultrafast-path /path/to/spring-ultrafast/crates/ultrafast
cd local-app
cargo test
```

Relative overrides are resolved from the directory where you run `ultrafast new`. The manifest records the resolved absolute path; omit this flag to share the app with users who do not have that checkout.

## Where to make changes

- `src/main.rs` starts the application context and embedded HTTP server.
- `src/hello.rs` defines the `GET /hello` controller.
- `resources/application.yml` sets the greeting and the server address and port. It is embedded at build time. Override the port at launch with `cargo run -- --server.port=8081`.
- `src/tests.rs` dispatches a request through the real controller and checks the configured response without opening a port.
