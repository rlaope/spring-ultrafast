# Jakarta Servlet heap adapters

`http.toml` provides the Servlet API subset used by translated security
filters: first header lookup (case-insensitive), response status, a reentrant
`FilterChain#doFilter` and Servlet exception identity. The synchronous
`ultrafast_security_host::servlet::dispatch_filters` entry takes the original
heap, the ordered Java filter references, owned request headers and a host
terminal function with an optional heap-local binding. It never locks or creates
a second heap. A filter may short-circuit, mutate status, or resume and observe
the terminal result. Native servlet handles are invalidated at request exit.

The adapter is for the ordinary `REQUEST` dispatch; wrappers, async/error
redispatch and response bodies are not implemented by this boundary. Boot
mounting and MVC invocation are not implied by this mapping. Run
`python3 crates/ultrafast-security/tests/java/servlet_host_golden.py` for the
real Spring Web 7.0.11/Jakarta Servlet 6.1 differential; its Rust driver hosts
the translated Java filter, while the JVM driver uses Spring's mock servlet
transport. Both exercise the real filter logic, not a translated Boot app.
