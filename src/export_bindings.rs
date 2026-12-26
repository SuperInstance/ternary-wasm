//! Export bindings — wasm-bindgen style exports without the dependency.
//!
//! These are `#[no_mangle] extern "C"` functions that a WASM host can call.
//! On native target they just expose C ABI functions.

use std::sync::Mutex;

use crate::browser_engine::BrowserEngine;
use crate::cell_engine::CellEngine;
use crate::wasm_bridge::{Trit, Tryte, WasmBridge};
use crate::wasm_config::WasmConfig;

// One engine and one grid per module, behind locks so that native hosts may
// call from several threads.
static ENGINE: Mutex<Option<BrowserEngine>> = Mutex::new(None);
static CELLS: Mutex<Option<CellEngine>> = Mutex::new(None);

fn with_engine<T>(f: impl FnOnce(&mut BrowserEngine) -> T) -> T {
    let mut guard = ENGINE.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(|| BrowserEngine::new(WasmConfig::default())))
}

fn with_cells<T>(f: impl FnOnce(&mut CellEngine) -> T) -> T {
    let mut guard = CELLS.lock().unwrap_or_else(|p| p.into_inner());
    f(guard.get_or_insert_with(|| CellEngine::new(&WasmConfig::default())))
}

/// Initialize the engine with a PRNG seed.
#[no_mangle]
pub extern "C" fn ternary_init(seed: u64) {
    let config = WasmConfig::with_seed(seed);
    with_cells(|c| *c = CellEngine::new(&config));
    with_engine(|e| *e = BrowserEngine::new(config));
}

/// Spawn a new agent; returns its ID or -1 on failure.
#[no_mangle]
pub extern "C" fn ternary_spawn_agent() -> i32 {
    with_engine(|e| e.spawn_agent().map(|id| id as i32).unwrap_or(-1))
}

/// Spawn an agent whose state is the signed 16-bit value with these two bytes.
/// Returns its ID, or -1 if the value is outside -364..=364 or the engine is
/// full.
#[no_mangle]
pub extern "C" fn ternary_spawn_agent_value(low: i32, high: i32) -> i32 {
    let value = i32::from(((low & 0xFF) | ((high & 0xFF) << 8)) as u16 as i16);
    if !(-364..=364).contains(&value) {
        return -1;
    }
    let tryte = Tryte::from_i32(value);
    with_engine(|e| {
        e.spawn_agent_with_state(tryte)
            .map(|id| id as i32)
            .unwrap_or(-1)
    })
}

/// Run N evolution ticks.
#[no_mangle]
pub extern "C" fn ternary_tick(n: u32) {
    with_engine(|e| e.tick_n(n));
}

/// Get an agent's state as a packed i32 (lower 16 bits = tryte value).
#[no_mangle]
pub extern "C" fn ternary_get_agent_state(id: u32) -> i32 {
    with_engine(|e| e.get_agent(id).map(|a| a.state.to_i32()).unwrap_or(0))
}

/// Get the current tick.
#[no_mangle]
pub extern "C" fn ternary_current_tick() -> u64 {
    with_engine(|e| e.current_tick())
}

/// Get alive agent count.
#[no_mangle]
pub extern "C" fn ternary_alive_count() -> u32 {
    with_engine(|e| e.alive_count() as u32)
}

/// Get total agent count.
#[no_mangle]
pub extern "C" fn ternary_agent_count() -> u32 {
    with_engine(|e| e.agent_count() as u32)
}

/// Get engine state hash.
#[no_mangle]
pub extern "C" fn ternary_state_hash() -> u64 {
    with_engine(|e| e.state_hash())
}

/// Serialize trits into a buffer, four to a byte. Returns the number of bytes
/// written, or 0 if `out_len` is too small (nothing is written).
/// `trit_data` is a pointer to i8 array of `trit_count` trits.
/// `out_buf` is a pointer to u8 array of `out_len` bytes.
///
/// # Safety
/// Caller must ensure valid pointers and sufficient buffer size.
#[no_mangle]
pub unsafe extern "C" fn ternary_serialize_trits(
    trit_data: *const i8,
    trit_count: usize,
    out_buf: *mut u8,
    out_len: usize,
) -> usize {
    if trit_data.is_null() || out_buf.is_null() || out_len < trit_count.div_ceil(4) {
        return 0;
    }
    let trits: Vec<Trit> = (0..trit_count)
        .map(|i| Trit::from_i8(*trit_data.add(i)))
        .collect();
    let serialized = WasmBridge::serialize_trits(&trits);
    let copy_len = serialized.len();
    core::ptr::copy_nonoverlapping(serialized.as_ptr(), out_buf, copy_len);
    copy_len
}

/// Set a cell to a literal value, clamped to -364..=364. Ignored if the grid
/// is full.
#[no_mangle]
pub extern "C" fn ternary_cell_set_literal(row: u32, col: u32, value: i32) {
    let expr = crate::cell_engine::CellExpr::Literal(Tryte::from_i32(value));
    with_cells(|c| c.set_cell(row, col, expr));
}

/// Evaluate all cells.
#[no_mangle]
pub extern "C" fn ternary_cell_evaluate_all() {
    with_cells(|c| {
        c.evaluate_all();
    });
}

/// Get a cell's value.
#[no_mangle]
pub extern "C" fn ternary_cell_get_value(row: u32, col: u32) -> i32 {
    with_cells(|c| c.get_value(row, col).to_i32())
}
