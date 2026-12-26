# ternary-wasm

**Ternary agents in the browser. A small engine for ternary evolution, spreadsheet cells, and agent simulation — compiled to WebAssembly with zero dependencies.**

## Why This Exists

Most ML inference happens on servers. But for interactive applications — spreadsheets with embedded intelligence, simulations users can tweak in real-time, educational tools that show how ternary networks evolve — you need computation in the browser. The problem: browser WASM has no threads or clock by default, and tight memory budgets.

This crate solves those constraints by design. It's a complete ternary agent system built on:
- **XorShift64 PRNG** — deterministic, seed-based randomness (no `rand` crate needed)
- **Plain `std`** — builds for `wasm32-unknown-unknown`; `no_std` is not supported
- **C ABI exports** — `#[no_mangle] extern "C"` functions that JavaScript can call directly, no wasm-bindgen required
- **Bounded counts** — a configurable limit on agents and on cells

The result: a ternary engine with integer-only, seeded simulations.

## The Key Insight

The engine uses only integers and a seeded PRNG, so the same seed and the same calls give the same result in a browser and on a server. Values are small: a tryte holds -364..=364, and sums and products beyond that are clamped.

## Quick Start

### Rust (native development/testing)

```rust
use ternary_wasm::{BrowserEngine, WasmConfig};

// Create engine with deterministic seed
let config = WasmConfig::with_seed(42);
let mut engine = BrowserEngine::new(config);

// Spawn ternary agents
let a = engine.spawn_agent().unwrap();
let b = engine.spawn_agent().unwrap();

// Connect them (affinity link)
engine.connect(a, b);

// Evolve the system 100 ticks
engine.tick_n(100);

// Check agent state
let agent = engine.get_agent(a).unwrap();
println!("Agent {}: energy = {}", agent.id, agent.energy);
```

### Spreadsheet Cells

```rust
use ternary_wasm::{CellEngine, WasmConfig};
use ternary_wasm::cell_engine::CellExpr;
use ternary_wasm::wasm_bridge::Tryte;

// Create a 10×10 grid of ternary spreadsheet cells
let config = WasmConfig::default();
let mut cells = CellEngine::new_grid(10, 10, &config);

// Set cell (0,0) to literal value 42 (encoded as a ternary tryte)
cells.set_cell(0, 0, CellExpr::Literal(Tryte::from_i32(42)));

// Reference another cell
cells.set_cell(0, 1, CellExpr::Ref((0, 0)));

// Evaluate the entire grid; the list holds any cells caught in a cycle
assert!(cells.evaluate_all().is_empty());
assert_eq!(cells.get_value(0, 1).to_i32(), 42);
```

### Building for WASM

```bash
# Install the target
rustup target add wasm32-unknown-unknown

# Build as cdylib
cargo build --target wasm32-unknown-unknown --release

# The output .wasm file has C ABI exports that JS can call directly
```

## Architecture

### Module Layout

```text
ternary-wasm
├── wasm_bridge        # Trit/Tryte types, serialize/deserialize for JS↔Rust
├── browser_engine     # Agent evolution engine (spawn, connect, tick)
├── cell_engine        # Spreadsheet cell evaluation (formulas, references)
├── export_bindings    # #[no_mangle] extern "C" functions for JS
└── wasm_config        # Memory limits, stack size, PRNG seed
```

### Data Types

| Type | Size | Range | Description |
|------|------|-------|-------------|
| `Trit` | 1 byte | {-1, 0, +1} | Single ternary digit |
| `Tryte` | 6 bytes | [-364, +364] | 6 trits, one per byte; ternary "byte" |

A **tryte** is the ternary analog of a byte: 6 ternary digits. Where a byte is 8 bits (256 values), a tryte is 6 trits (3⁶ = 729 values, balanced around zero). It's the natural unit for ternary computation.

### BrowserEngine

The evolution engine manages a population of ternary agents. Each agent has a state (a tryte), an energy from 0 to 255, and a list of connections. On each `tick()`, every agent with a connection adds the lowest trit of its **first** neighbour to its own, modulo 3, and gains or loses one energy by the result. The C ABI has no call to connect agents, so ticks only change states for agents connected from Rust.

### CellEngine

The spreadsheet engine treats each cell as a tiny ternary agent with an expression:

```rust
use ternary_wasm::cell_engine::CellRef;
use ternary_wasm::wasm_bridge::Tryte;

pub enum CellExpr {
    Literal(Tryte),              // Constant value
    Ref(CellRef),                // Another cell, (row, col)
    Sum(CellRef, CellRef),       // Integer sum, clamped
    Product(CellRef, CellRef),   // Integer product, clamped
    Threshold(CellRef, CellRef), // +1, 0 or -1: first compared with second
}
```

`evaluate_all()` recomputes every cell, following references to any depth. Cells on a cycle, and cells that read them, get no value: they are returned in the list, `try_get_value` gives `None`, and `get_value` gives zero.

### WasmConfig

`max_agents` limits both agents and cells. `memory_limit`, `stack_size` and `max_eval_depth` are hints for the host; the engines do not enforce them.

## Design Principles

**Little `unsafe`** — The one `unsafe` function, `ternary_serialize_trits`, takes raw pointers from the host.

**Deterministic** — Same seed → same simulation, always. XorShift64 is a well-understood PRNG with a 64-bit state. It's not cryptographically secure (don't use it for key generation), but it's perfect for reproducible simulations.

**C ABI exports** — Instead of depending on wasm-bindgen (which adds build complexity and JS glue code), the crate exports plain `extern "C"` functions. JavaScript calls these via `WebAssembly.instantiate()` and reads memory directly from the WASM linear memory. Simpler, smaller, faster to load.

## API Reference

### BrowserEngine

| Method | Description |
|--------|-------------|
| `new(config: WasmConfig)` | Create engine |
| `spawn_agent() → Option<u32>` | Add agent, returns ID |
| `connect(a, b)` | Link two agents |
| `tick()` | Advance one step |
| `tick_n(n)` | Advance N steps |
| `get_agent(id) → Option<&TernaryAgent>` | Inspect one agent |

### CellEngine

| Method | Description |
|--------|-------------|
| `new_grid(rows, cols, config)` | Create spreadsheet grid |
| `set_cell(row, col, expr)` | Set cell formula |
| `get_value(row, col) → Tryte` | Read computed value |
| `try_get_value(row, col) → Option<Tryte>` | `None` if missing, stale or cyclic |
| `evaluate_all()` | Recompute entire grid |

### WasmConfig

| Method | Description |
|--------|-------------|
| `default()` | Reasonable defaults |
| `with_seed(seed: u64)` | Custom PRNG seed |

### wasm_bridge

| Type | Description |
|------|-------------|
| `Trit` | Single ternary digit (i8) |
| `Tryte` | 6-trit ternary number |

## Ecosystem Connections

- **`ternary-hardware`** — Hardware simulation for ternary circuits
- **`ternary-circuit`** — Logical circuit design with ternary gates
- **`ternary-compiler`** — Expression compiler (can target this engine)
- **`ternary-transform`** — Data transformation pipeline
- **`ternary-protocol`** — Network protocol for distributed ternary agents

## Open Questions

- **Incremental updates**: `evaluate_all()` recomputes the entire grid. Tracking dependents would be faster for large spreadsheets.
- **SharedArrayBuffer**: Could use `SharedArrayBuffer` for parallel agent evolution in the browser, but browser support is still inconsistent.
- **Serialization format**: The `wasm_bridge` module handles JS↔Rust conversion, but there's no standard binary format for persisting ternary state. A protobuf or flatbuffers schema would help.
- **GPU compute**: WebGPU is maturing. A WebGPU compute shader for agent evolution would blow the CPU implementation out of the water, but would require a completely different code path.

## Install

```toml
[dependencies]
ternary-wasm = "0.2"
```

The current release number is listed on crates.io (see crates.io).

## Version history

- **0.2.0** (see crates.io): Cell formulas now update when their inputs change, and cycles end.
- **0.1.0** (see crates.io): first release.

## License

MIT
