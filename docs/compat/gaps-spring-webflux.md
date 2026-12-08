# spring-webflux — behaviour gaps found while porting

Spring tests that were read while porting but not ported because ultrafast-webflux lacks the API or behaves differently; the main run picks these up.

- `org.springframework.web.reactive.function.client.DefaultClientRequestBuilderTests#bodyClass` — `body(Publisher, Class)` encodes a publisher with the message writers — missing API (only raw bytes `body(..)`)
- `org.springframework.web.reactive.function.client.DefaultClientRequestBuilderTests#build` — `httpRequest(consumer)` edits the native request and `writeTo(ClientHttpRequest, strategies)` writes headers/cookies — missing API `httpRequest`, `ClientRequest::write_to`
- `org.springframework.web.reactive.function.client.DefaultClientRequestBuilderTests#from` (ported partially) — `cookies(consumer)` replaces the copied cookie `baz` with `quux` — missing API `ClientRequestBuilder::cookies`; the port checks the rest of the copy
- `org.springframework.web.reactive.function.client.DefaultClientRequestBuilderTests#method` — `ClientRequest.Builder#method(..)` changes the method of a built request — missing API `ClientRequestBuilder::method`
- `org.springframework.web.reactive.function.client.DefaultClientRequestBuilderTests#url` — `ClientRequest.Builder#url(..)` changes the URL — missing API `ClientRequestBuilder::url`
- `org.springframework.web.reactive.function.client.DefaultClientResponseBuilderTests#mutate` — `ClientResponse#mutate()` copies status, headers, cookies, body and log prefix — missing API `ClientResponse::mutate`
- `org.springframework.web.reactive.function.client.DefaultClientResponseBuilderTests#mutateWithCustomStatus` — `mutate()` keeps a non-standard status (499) — missing API `ClientResponse::mutate`
- `org.springframework.web.reactive.function.client.DefaultClientResponseTests#createError` — `createError()` gives a `Mono.error(WebClientResponseException)` — missing API `ClientResponse::create_error`
- `org.springframework.web.reactive.function.client.DefaultClientResponseTests#createException` — the message is `404 Not Found from UNKNOWN https://example.org:9999/app/path` (request method + sanitized URI) — a `ClientResponse::create(..)` response carries no request, so the message is only `404 Not Found`; no builder API sets the request
- `org.springframework.web.reactive.function.client.DefaultClientResponseTests#createExceptionAndDecodeContent` — `WebClientResponseException#getResponseBodyAs(Map.class)` decodes the error body as JSON — missing API `response_body_as`
- `org.springframework.web.reactive.function.client.DefaultClientResponseTests#createExceptionAndDecodeWithoutContent` — `getResponseBodyAs` returns null for an empty body — missing API `response_body_as`
- `org.springframework.web.reactive.function.client.DefaultClientResponseTests#toEntityList` — `toEntityList(Class)` collects the body items into a list entity — missing API `to_entity_list`
- `org.springframework.web.reactive.function.client.DefaultClientResponseTests#toEntityListWithUnknownStatusCode` — same for status 999 — missing API `to_entity_list`
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#apply` — `builder.apply(consumer)` — missing API `WebClientBuilder::apply`
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#basic` — a request without explicit headers reaches the `ExchangeFunction` with empty headers — ultrafast's `RequestSpec` always adds `Accept: */*` before the filters run
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#bodyObjectPublisher` — `bodyValue(Mono)` is an `IllegalArgumentException` — no publisher type in Rust; `body_value` takes any `Serialize` value
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#cloneBuilder` — `WebClient.Builder#clone()` copies base URL, filters, codecs and exchange function — missing API (`WebClientBuilder` is not `Clone`, no `exchange_function`)
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#defaultHeaderAndCookieCopies` — a builder reused after `build()` does not change the first client, and `defaultCookies(consumer)` — missing API `default_cookies`; `WebClientBuilder::build` consumes the builder
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#defaultHeaderAndCookieOverrides` — a request `header("Accept", ..)` replaces the builder's `defaultHeader("Accept", ..)` — ultrafast appends it (`HttpHeaders::add`), so the default value stays first
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#defaultRequest` — `defaultRequest(spec -> ..)` customises every request — missing API `default_request`
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#defaultRequestOverride` — a request `accept(..)` overrides the `defaultRequest` one — missing API `default_request`
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#httpRequest` — `httpRequest(consumer)` on the request spec — missing API
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#mutateDoesCopy` — `mutate()` builders expose `filters(..)`, `defaultHeaders(..)`, `defaultCookies(..)` consumers — missing APIs on `WebClientBuilder`
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#onStatusHandlerRegisteredGlobally` — `defaultStatusHandler(..)` on the builder — missing API
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#onStatusHandlerRegisteredGloballyHaveLowerPrecedence` — request `onStatus` beats `defaultStatusHandler` — missing API `default_status_handler`
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#switchToErrorOnEmptyClientResponseMono` — an `ExchangeFunction` completing empty gives `The underlying HTTP client completed without emitting a response.` — `ExchangeFunction` returns `Result<ClientResponse>`, there is no empty case
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#uriBuilder` — `uri(Function<UriBuilder, URI>)` builds the request URI against the base URL — missing API (`uri` takes a template and vars only)
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#uriBuilderWithPathOverride` — `replacePath` through the uri builder function — missing API
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#uriBuilderWithUriTemplate` — same plus the `WebClient.uriTemplate` attribute — missing API
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#uriTemplateAttribute` — the request carries attribute `org.springframework.web.reactive.function.client.WebClient.uriTemplate` = `/base/{id}` — ultrafast sets no such attribute
- `org.springframework.web.reactive.function.client.DefaultWebClientTests#withNullAttribute` — `attribute("foo", null)` leaves the attribute absent — attributes are `String` values, no null
