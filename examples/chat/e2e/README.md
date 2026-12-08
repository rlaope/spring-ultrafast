# chat STOMP e2e (Node, @stomp/stompjs)

A browser-grade STOMP client against `examples/chat`. Node 22+ (global `WebSocket`).

```sh
cargo run -p chat -- --server.port=8080          # terminal 1
cd examples/chat/e2e && npm install && npm run e2e   # terminal 2
# or without a local install:
npx -y -p @stomp/stompjs@7.5.0 node stomp-e2e.mjs ws://127.0.0.1:8080/ws
```

It connects two clients (STOMP 1.2), checks the `@SubscribeMapping` reply on `/app/rooms`,
publishes to `/app/chat/general` and requires the broadcast on `/topic/room.general` at both
subscribers. Prints `stomp-e2e: OK ...` and exits 0, otherwise exits 1.

`examples/chat/tests/stomp_round_trip.rs` covers the same flow (and more) with a Rust client
and runs in CI with `cargo test`.
