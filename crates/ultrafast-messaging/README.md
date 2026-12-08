# ultrafast-messaging

Rust replacement for Spring Framework's `spring-messaging` (tag v7.0.11). STOMP over
WebSocket is wired up by `ultrafast-websocket`. This crate holds the transport-independent
pieces, which T15 (JMS) builds on.

## API for other crates (Spring name → Rust)

| Spring | Rust | Notes |
|---|---|---|
| `Message<T>`, `GenericMessage` | `Message<T>` | Channels carry `Message<Bytes>` (the serialized form). Typed payloads exist only at the edges. |
| `MessageHeaders` | `MessageHeaders` | Cheap clone that shares storage. `get_as::<T>()` gives typed access. `id` and `timestamp` behave as in Spring. |
| `MessageBuilder` | `MessageBuilder` | `with_payload`, `from_message`, `set_header`, `copy_headers[_if_absent]`, `create_message(payload, headers)`. |
| `MessageHeaderAccessor`, `NativeMessageHeaderAccessor` | `MessageHeaderAccessor` | A shared handle (Java reference semantics). `set_leave_mutable`, `get_accessor_of(&msg)`, `get_mutable_accessor`, native headers. |
| `SimpMessageHeaderAccessor`, `StompHeaderAccessor` | same names | Deref to `MessageHeaderAccessor`. |
| `MessageChannel`, `SubscribableChannel`, `MessageHandler` | traits of the same names | `send` returns `Ok(false)` when an interceptor drops the message. Closures implement `MessageHandler`. |
| `ChannelInterceptor` / `ExecutorChannelInterceptor` | `ChannelInterceptor` | `pre_send`, `post_send`, `after_send_completion`, `before_handle`, `after_message_handled`. |
| `ExecutorSubscribableChannel` | same | Delivers on the caller's thread, or through a `TaskExecutor` (`TokioTaskExecutor`). |
| `ImmutableMessageChannelInterceptor` | same | |
| `MessageConverter`, `SmartMessageConverter` | `MessageConverter` | `from_message(&msg, TargetType)` and `to_message(&Payload, Option<&MessageHeaders>)`. Use the free function `converter::from_message::<T>(&conv, &msg)` for typed reads. |
| `StringMessageConverter`, `ByteArrayMessageConverter`, `JacksonJsonMessageConverter`, `CompositeMessageConverter` | `StringMessageConverter`, `ByteArrayMessageConverter`, `JsonMessageConverter` (serde_json), `CompositeMessageConverter::defaults()` | |
| `SimpMessagingTemplate` | same | `convert_and_send`, `convert_and_send_with_headers`, `convert_and_send_to_user`, `send`, `do_send`. |
| `StompEncoder`, `StompDecoder`, `BufferingStompDecoder` | same | STOMP 1.2 codec. |
| `SimpleBrokerMessageHandler`, `DefaultSubscriptionRegistry` | same | In-memory broker: SUBSCRIBE/UNSUBSCRIBE/SEND/MESSAGE/DISCONNECT, heart-beats, SpEL `selector` header. |
| `@MessageMapping`, `@SubscribeMapping`, `@SendTo`, `@SendToUser`, `@Payload`, `@DestinationVariable`, `@Header` | `#[message_controller]` on the struct and its impl, plus `#[message_mapping]`, `#[subscribe_mapping]`, `#[send_to]`, `#[send_to_user]`, `#[payload]`, `#[destination_variable]`, `#[header]` | Handlers may return `()`, `Option<T>`, `Result<T, E>` or any serde value. `async fn` is supported. |
| `AntPathMatcher` (destinations) | `AntPathMatcher` | Also supports the `.` separator. |

`MessagingException` is one enum with variants named after Spring's exception classes
(`MessageDelivery`, `MessageConversion`, `MessageHandling`, `StompConversion`, ...).

## Tests

`cargo test -p ultrafast-messaging` runs 201 tests ported from Spring's own test classes
(`MessageHeadersTests`, `MessageBuilderTests`, `MessageHeaderAccessorTests`,
`NativeMessageHeaderAccessorTests`, `StompDecoderTests`, `StompEncoderTests`,
`BufferingStompDecoderTests`, `StompHeaderAccessorTests`, `DefaultSubscriptionRegistryTests`,
`SimpleBrokerMessageHandlerTests`, `ExecutorSubscribableChannelTests`,
`SimpMessagingTemplateTests`, `StringMessageConverterTests`,
`DestinationPatternsMessageConditionTests`, ...). The mapping is in
`compat/mapping/spring-messaging.toml`.
