# ultrafast-jdk

`ultrafast-jdk` implements selected JDK APIs for translated Java programs.
The registry entries in `mappings/jdk/` are the supported symbol list, not a
claim of general JDK or Spring application compatibility. Every entry is
exercised in `tests/java` by comparing actual JVM and native stdout.

| Registry | Golden | Coverage exercised |
| --- | --- | --- |
| `base64.toml` | `Base64Probe` | URL alphabet, complete or omitted padding, ignored trailing bits, errors, singleton identity |
| `lang.toml` | `LangProbe` | UTF-16 concatenation, prefix and suffix operations, Java whitespace, null and index errors, signed `Math.max` |
| `charset.toml` | `CharsetProbe` | Standard UTF-8 singleton, supplementary characters, unpaired surrogate replacement, independent byte arrays |
| `time.toml` | `TimeProbe` | ISO `LocalDate`, clock and normalized epoch `Instant`, calendar bounds, formatting, equality and hashes |
| `locale.toml` | `LocaleProbe` | `Locale.ENGLISH` and the Java object protocol through both declared and erased receiver types |
| `case.toml`, `locale.toml` | `CaseProbe`, `FullCaseProbe` | Simple Unicode case equality and full String casing; expansions, Greek final sigma at word boundaries, Lithuanian, Turkish and Azeri rules, supplementary and unpaired UTF-16, per-heap default locale changes, identity and null exceptions |
| `zones.toml` | `ZoneProbe` | Region IDs and aliases, fixed and prefixed offsets, historical and recurring transitions, DST gaps and overlaps, epoch round trips, Object protocol and exception classes |
| `math.toml` | `MathProbe` | BigInteger arithmetic beyond 64 bits, scaled BigDecimal factories and comparison, extreme scales, caches, object protocol and null arguments |
| `atomic.toml` | `AtomicProbe` | AtomicInteger construction, volatile set/get, get-and-update, compare-and-set, signed wraparound and receiver identity |
| `date_formatter.toml` | `DateFormatProbe` | PetClinic's `yyyy-MM-dd` pattern with the ISO calendar, year of era and EXCEEDS_PAD sign rules |
| `optional.toml` | `OptionalProbe` | Identity, lazy branches, erased SAM calls, null rules, Object methods and original thrown-object identity |
| `objects.toml` | `ObjectsProbe` | Reentrant equality, hash and string conversion, varargs hashing, receiver and exception identity, and null handling |
| `lists.toml` | `ListProbe` | ArrayList and the two-element List.of overload: interfaces, bulk add, Object methods, fail-fast iteration, immutable mutation errors and typed arrays |
| `comparator.toml` | `ComparatorProbe` | Both reference-key comparing factories, comparison dispatch, left-to-right callbacks, and original errors |
| `stream.toml` | `StreamProbe`, `SetStreamProbe`, `SortStreamProbe` | Lazy sequential stages, stable comparator sorting and callback order, short-circuit findFirst, list/set terminals and reuse errors |
| `hash.toml` | `HashOrderProbe` | HashMap and HashSet encounter order, linked-set insertion order, Java callbacks, resizing/tree-bin split and deletion, null keys and live map views |
| `linked_hashmap.toml` | `LinkedMapProbe` | Insertion-ordered maps, overwrites, removal/reinsertion and identity/order of the live key view |
| `throwable.toml` | `ThrowableProbe` | Exception constructors, explicit and derived messages, cause identity and callback order, localized-message dispatch, parse offsets and intrinsic fault messages |
| `class.toml` | `ClassProbe` | Canonical class tokens, assignability, names, and the default application class-loader token (no dynamic loading) |
| `string_bridge.toml` | `StringBridgeProbe` | UTF-16 substring search via CharSequence callbacks; byte/char construction into the original receiver, with UTF-8 as the default charset |
| `collections.toml` | `SingletonProbe` | Set singleton factories, null members, immutability, iteration and reentrant Object methods |
| `function.toml` | `BiFunctionProbe` | Erased BiFunction dispatch for lambdas and method references, including boxing, null and Java exception identity |

`crypto.toml` is covered by `CryptoProbe`: RFC 4231 HmacSHA256 tags,
key-byte ownership, repeated `doFinal`, null and invalid-key cases, and SHA-256
and MD5 digest updates, finalization and reset. Native providers use RustCrypto.
Only the constant names `HmacSHA256`, `SHA-256`, and `MD5` are admitted at their
respective factories; provider selection and other algorithms are not linked.
The Mac key adapter accepts keys constructed by the linked `SecretKeySpec`.
MD5 is present for Java interoperability, not for new security designs.

Formatter support (`formatter.toml`) covers `%s`, `%b`, `%c`, `%h`, `%d`,
`%x`, `%f` with `BigDecimal`, `%n`, and `%%`. `FormatterProbe` compares literal
and computed formats, indexed arguments, flag validation, UTF-16 precision,
locale-specific digits/grouping and reentrant `Formattable` and `toString`
callbacks. `jdk-formatter-data` exports public `DecimalFormatSymbols` from the
build JDK; Java is not involved at runtime. Float/double varargs require
translator support. Date/time, octal, scientific and hexadecimal floating
conversions are outside this subset.

`map_entries.toml` links live, cached `entrySet()` views for HashMap,
LinkedHashMap and natural-order TreeMap. Adapters can invoke the erased slots
`entrySet()`, `iterator()`, `hasNext()`, `next()`, `getKey()`, `getValue()` and
`setValue(java.lang.Object)` on the same heap. Iteration follows node IDs in
encounter order; it never hashes or compares a key to retrieve the value.
`MapEntriesProbe` compares live updates, iterator invalidation and ordering
with the JVM, including keys that print when their protocol methods run.

`regex.toml` links the Pattern factories and matcher/split operations,
stateful Matcher searches and captures, and the String `matches`, `split`, and
`replaceAll` virtuals. The `jdk-regex-data` feature exports Unicode properties,
case folds, names, normalization data, and grapheme classifications from the
build JDK. The clean-room engine executes in Rust over UTF-16; it does not
launch Java or use the Rust regex crate. A Matcher retains its CharSequence
and invokes its live `charAt` and `subSequence` methods on the translated heap.
`RegexProbe` compares those callbacks, errors, capture state, and replacements
through the registry and generated binary. Separate oracle tests compare both
syntax diagnostics and pattern/input matches, including lone surrogates and
canonical equivalence, against the producing JDK. Run the full engine corpus
with `cargo test --locked -p ultrafast-jdk --features jdk-regex-data`.

`DateTimeFormatter.ofPattern(String)` is guarded at translation time: only
constant `yyyy-MM-dd` is linked. Other patterns and runtime strings fail with
`UF0001`; no general pattern parser or locale-specific styles are linked.

For `ZoneId.of(String)` and `Instant.atZone(ZoneId)`, the `jdk-zone-data`
feature exports the build JDK's IANA tzdb wall-offset history and recurring
transition rules for every available region. The source is `ZoneRulesProvider`
from the selected build JDK (not the OS time-zone database). Its IANA version
is available as `ultrafast_jdk::time::zones::TZDB_VERSION`. Rebuilding with a
patched JDK picks up that JDK's rules; the binary never launches Java or reads
zoneinfo files. The OpenJDK 17.0.21.1 and 26.0.2.1 golden runs used tzdb
`2026f` and `2026b`, respectively. This covers converting an instant to local
time, not `systemDefault`, local-time resolution, or the general `ZoneRules` API.

`String.equalsIgnoreCase` is locale-independent. Enabling its registry entry
selects `jdk-case-data`, which exports simple case data from the build JDK
(`JAVA_HOME`, or `java` on `PATH`). It embeds that table in the binary;
no Java installation or locale query is needed at runtime for this method.

`jdk-full-case` exports the build JDK's full character mappings, the context
properties used by `ConditionalSpecialCasing`, and its word-break automata and
Thai dictionary. Lower and upper casing run over UTF-16, including lone
surrogates. The default locale starts with the producing JDK's startup locale
(including its locale properties); `Locale.setDefault(Locale)` changes the
locale used by no-argument casing on the translated heap. Explicit locales
always take precedence. The binary does not query a JVM or rediscover another
host's startup locale when moved to that host.

Run `cargo test --locked -p ultrafast-jdk -- --nocapture` with Java 17 or
newer (`JAVA_HOME` or `PATH`). The golden runner uses javac attribution and
the same mapped registry, Rust generation and byte comparison as the
translator's adapter test.

For development against the current CLI, load `--mappings mappings/jdk` and
bind `--adapter-crate ultrafast-jdk=crates/ultrafast-jdk` from the workspace
root. Use absolute paths when invoking the CLI elsewhere. Unknown symbols
still fail lowering with `UF0001`. Check-only does not run generated Rust.

The linked HashMap and HashSet operations use Java's `h ^ (h >>> 16)`,
power-of-two tables, load factor 0.75 and linked bucket traversal. At the
OpenJDK thresholds, collision bins resize, treeify, split, or flatten; the
red-black root moves to the front of its bucket. The build JDK is probed for
`HashSet(Collection)`'s capacity rule, which differs between OpenJDK 17 and
26. LinkedHashSet iterates by insertion order. Where Java compares object
identity hashes (including a tree tie between non-Comparable keys), order
uses this heap's identity hashes rather than numbers from a separate JVM
process. Other collection APIs, charset producers, non-ISO chronologies and
locale-sensitive formatters are not implied by these mappings. Locale hashes
use the OpenJDK 26 algorithm; Java
requires consistency and equal-object hashes, not one numeric value across
JDK versions. `LocalDate.now()` uses the host local time zone; this is not
evidence of parity with JVM-specific time-zone overrides.
