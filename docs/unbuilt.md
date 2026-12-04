# The map of the unbuilt

Written by `tests/step_conformance.rs` over every capture on disk: for each pair of
consecutive dumps, the inexact reasons (why the engine left the exact contract) and the
classes that differ, by frequency, each with one example pair. Regenerate with
`BROODLING_STEP_REPORT=docs/unbuilt.md cargo test --release -p broodling-oracle
--test step_conformance`. What is built but shown by no capture is listed by hand
in `docs/unwitnessed.md`.

```text
5976 pairs: 5976 equal, 0 inexact, 0 differing while exact
first inexact reason of each pair:
inexact reasons, every one per pair:
classes differing in exact pairs:
classes differing in inexact pairs:
```
