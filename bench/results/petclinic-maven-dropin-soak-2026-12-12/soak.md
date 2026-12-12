# PetClinic Maven drop-in soak

**PASS** — [raw JSON](soak.json)

- Source: spring-ultrafast `a6f6c4775c929ec4b2bce1bd7877f9ab904ede49`; PetClinic `1a87d2987d2cb7bd4247859db286b068cad1c40c`.
- Binary SHA-256: `53ed0d421683f206ac49cbfebced10343a96c1f0d2a05be4f779c7cad78c5c0b`.
- UTC interval: 2026-12-11T02:49:00.639+00:00 to 2026-12-12T02:49:01.169+00:00.
- Traffic: 300 req/s aggregate, one evenly weighted URL list, 32 connections; 25,906,959 requests recorded (99.95% of schedule).
- Errors: **0** (non-200 responses and transport errors); HTTP status counts `{'200': 25906959}`, transport counts `{}`.
- Memory (physical footprint (proc_pid_rusage)) samples: 1440; second-hour mean 16,205.333 KiB; last-hour mean 16,272.000 KiB; growth percent 0.411. `ps` RSS is recorded beside it for reference only.
- Clock gaps (>120 seconds or a backwards clock): 0.
- Runner failure: none.

A pass requires all 1,440 minute slots, at least 99% of scheduled requests, no clock gaps or errors, and last-hour mean memory growth strictly below 5% against the second hour. The traffic phase excludes readiness. A short run never passes.
