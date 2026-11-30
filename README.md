# daimon-a2a

The coordination lifecycle Gateway uses for requests between conversations
("encargos"), following the [A2A v1.0.1](https://github.com/a2aproject/A2A)
task model plus one extension (`urn:daimon-matrix:a2a:coordination:v1`) for
what A2A leaves open:

- **Task state** (A2A): submitted, working, input-required, auth-required,
  completed, failed, canceled, rejected.
- **Delivery**: pending, uncertain, known-unsent, confirmed. An uncertain
  hand-off is inspected, never resent.
- **Return**: none, retained, delivered, incorporated. Failures, refusals and
  cancellations return to the caller exactly like results.
- **Hold**: none, held, released. A request can wait for a start condition
  (a time, another request finishing, capacity at the destination, a probe).
  While held nothing is handed off; it is released at most once, and an
  expired or canceled hold returns to the caller like any other outcome. A
  hand-off proven not to have arrived for lack of capacity can go back to
  held instead of failing.

A request is closed only when its task is terminal and the caller has
incorporated the outcome. The crate is one pure reducer (`Coordination::apply`)
over an append-only event list. Its tests walk every reachable state and prove:
the invariants hold, terminal tasks never change state, every open state offers
an action, and every state can still reach closed.

Built on the daimon app template conventions: `cargo xtask fmt`,
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo test`,
`cargo xtask layers` (the crate stays pure), `cargo xtask secrets`.
