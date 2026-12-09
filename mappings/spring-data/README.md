# Spring Data Java heap adapters

`page.toml` binds Spring Data Commons 4.2.0 pagination and the two-Optional
callback helper. The native page owns a copy of the input list, returns an
unmodifiable list view, and preserves Java object references (including `null`)
when invoking the callback. It follows Spring Data's last-page total adjustment.
These are value and callback adapters; they do not make an external repository
interface a working persistence proxy.

With Spring Data Commons 4.2.0 and Spring Core 7.0.11 in the local Maven cache:

```sh
cargo build --locked -p ultrafast-cli --bin ultrafast
python3 crates/ultrafast-data-jpa/tests/java/data_host_golden.py
```

The CLI uses the shipped registry without flags. The golden compares stdout from
both executions of the same Java source, including exception messages, callback
order and identity, pagination overflow boundaries, the read-only content view,
and null and empty Optional arguments.
