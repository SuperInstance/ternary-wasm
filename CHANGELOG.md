# Changelog

## 0.2.0

Cell formulas now update when their inputs change, and cycles end.

- `evaluate_all` recomputes every cell without recursion and returns the cells caught in a cycle. It no longer stops at depth 64.
- Grids and cell counts are limited to `max_agents`.
- `ternary_spawn_agent_value` keeps the sign, and returns -1 outside -364..=364.
- `ternary_serialize_trits` returns 0 when the buffer is too small.
- Non-ASCII strings survive the tryte round trip.
- The exports use locks instead of `static mut`.
- `no_std` never built; the claim is gone.
