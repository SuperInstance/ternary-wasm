//! Spreadsheet cell evaluation engine.
//!
//! Each cell is a tiny ternary agent that can reference other cells,
//! evaluate expressions, and propagate updates.

use std::collections::BTreeMap;

use crate::wasm_bridge::Tryte;
use crate::wasm_config::WasmConfig;

/// A cell reference (row, col).
pub type CellRef = (u32, u32);

/// Types of expressions a cell can contain.
#[derive(Debug, Clone)]
pub enum CellExpr {
    /// Literal tryte value.
    Literal(Tryte),
    /// Reference to another cell.
    Ref(CellRef),
    /// Sum of two cell references.
    Sum(CellRef, CellRef),
    /// Product of two cell references.
    Product(CellRef, CellRef),
    /// Threshold gate: if first ref > second ref, produce Pos; if < Neg; else Zero.
    Threshold(CellRef, CellRef),
}

/// A spreadsheet cell — a tiny ternary agent.
#[derive(Debug, Clone)]
pub struct Cell {
    pub row: u32,
    pub col: u32,
    pub expr: CellExpr,
    pub cached_value: Tryte,
    pub dirty: bool,
    pub generation: u32,
    /// Set by `evaluate_all` when the cell is on a reference cycle, or reads
    /// one. Its cached value is then zero.
    pub cyclic: bool,
}

impl Cell {
    pub fn new(row: u32, col: u32, expr: CellExpr) -> Self {
        Self {
            row,
            col,
            expr,
            cached_value: Tryte::ZERO,
            dirty: true,
            generation: 0,
            cyclic: false,
        }
    }

    pub fn ref_key(&self) -> CellRef {
        (self.row, self.col)
    }
}

/// The spreadsheet cell evaluation engine.
pub struct CellEngine {
    cells: Vec<Cell>,
    index: BTreeMap<CellRef, usize>,
    max_cells: usize,
}

impl CellEngine {
    /// An empty engine holding at most `config.max_agents` cells.
    pub fn new(config: &WasmConfig) -> Self {
        Self {
            cells: Vec::new(),
            index: BTreeMap::new(),
            max_cells: config.max_agents,
        }
    }

    /// Create a grid of zeros. A grid larger than `config.max_agents` is
    /// refused: the engine comes back with no cells.
    pub fn new_grid(rows: u32, cols: u32, config: &WasmConfig) -> Self {
        let mut engine = Self::new(config);
        let wanted = (rows as u64) * (cols as u64);
        if wanted == 0 || wanted > config.max_agents as u64 {
            return engine;
        }
        for r in 0..rows {
            for c in 0..cols {
                engine.set_cell(r, c, CellExpr::Literal(Tryte::ZERO));
            }
        }
        engine
    }

    fn find_cell(&self, key: CellRef) -> Option<usize> {
        self.index.get(&key).copied()
    }

    /// Set a cell's expression. Returns `false`, changing nothing, if this
    /// would need a new cell and the engine is full.
    pub fn set_cell(&mut self, row: u32, col: u32, expr: CellExpr) -> bool {
        if let Some(idx) = self.find_cell((row, col)) {
            self.cells[idx].expr = expr;
            self.cells[idx].dirty = true;
            self.cells[idx].generation = self.cells[idx].generation.saturating_add(1);
        } else if self.cells.len() < self.max_cells {
            self.index.insert((row, col), self.cells.len());
            self.cells.push(Cell::new(row, col, expr));
        } else {
            return false;
        }
        true
    }

    /// Get a cell's cached value; zero for a missing or cyclic cell.
    pub fn get_value(&self, row: u32, col: u32) -> Tryte {
        self.find_cell((row, col))
            .map(|i| self.cells[i].cached_value)
            .unwrap_or(Tryte::ZERO)
    }

    /// The cell's value, or `None` if it is missing, changed since the last
    /// `evaluate_all`, or cyclic.
    pub fn try_get_value(&self, row: u32, col: u32) -> Option<Tryte> {
        let cell = &self.cells[self.find_cell((row, col))?];
        (!cell.dirty && !cell.cyclic).then_some(cell.cached_value)
    }

    fn refs(expr: &CellExpr) -> Vec<CellRef> {
        match expr {
            CellExpr::Literal(_) => vec![],
            CellExpr::Ref(a) => vec![*a],
            CellExpr::Sum(a, b) | CellExpr::Product(a, b) | CellExpr::Threshold(a, b) => {
                vec![*a, *b]
            }
        }
    }

    /// Value of `expr` once every cell it reads has been computed. `None` if
    /// one of them has no value. A missing cell reads as zero.
    fn apply(&self, expr: &CellExpr, values: &[Option<Tryte>]) -> Option<Tryte> {
        let read = |key: CellRef| match self.find_cell(key) {
            Some(i) => values[i].map(Tryte::to_i32),
            None => Some(0),
        };
        let v = match expr {
            CellExpr::Literal(t) => return Some(*t),
            CellExpr::Ref(a) => read(*a)?,
            CellExpr::Sum(a, b) => read(*a)? + read(*b)?,
            CellExpr::Product(a, b) => read(*a)? * read(*b)?,
            CellExpr::Threshold(a, b) => (read(*a)? - read(*b)?).signum(),
        };
        Some(Tryte::from_i32(v))
    }

    /// Recompute every cell, following references to any depth. Returns the
    /// cells that have no value because they are on a cycle or read one.
    pub fn evaluate_all(&mut self) -> Vec<CellRef> {
        #[derive(Clone, Copy, PartialEq)]
        enum State {
            New,
            Open,
            Done,
        }
        let mut state = vec![State::New; self.cells.len()];
        let mut values: Vec<Option<Tryte>> = vec![None; self.cells.len()];
        // Depth-first with an explicit stack, so long chains cannot overflow.
        for start in 0..self.cells.len() {
            let mut stack = vec![start];
            while let Some(&i) = stack.last() {
                match state[i] {
                    State::New => {
                        state[i] = State::Open;
                        for key in Self::refs(&self.cells[i].expr) {
                            if let Some(j) = self.find_cell(key) {
                                if state[j] == State::New {
                                    stack.push(j);
                                }
                            }
                        }
                    }
                    State::Open => {
                        // A reference to a cell that is still open has no
                        // value yet: that is a cycle.
                        values[i] = self.apply(&self.cells[i].expr, &values);
                        state[i] = State::Done;
                        stack.pop();
                    }
                    State::Done => {
                        stack.pop();
                    }
                }
            }
        }

        let mut unresolved = Vec::new();
        for (cell, value) in self.cells.iter_mut().zip(values) {
            cell.cyclic = value.is_none();
            cell.cached_value = value.unwrap_or(Tryte::ZERO);
            cell.dirty = false;
            if cell.cyclic {
                unresolved.push(cell.ref_key());
            }
        }
        unresolved
    }

    /// Mark all cells as dirty.
    pub fn mark_all_dirty(&mut self) {
        for cell in &mut self.cells {
            cell.dirty = true;
        }
    }

    /// Number of cells.
    pub fn cell_count(&self) -> usize {
        self.cells.len()
    }

    /// Export all cell values as a flat vector of trytes.
    pub fn export_values(&self) -> Vec<Tryte> {
        self.cells.iter().map(|c| c.cached_value).collect()
    }

    /// Set the existing cells, in the order they were added, to these values.
    /// Returns how many were used; extra values are not stored.
    pub fn import_values(&mut self, values: &[Tryte]) -> usize {
        for (i, &val) in values.iter().enumerate() {
            if i < self.cells.len() {
                self.cells[i].expr = CellExpr::Literal(val);
                self.cells[i].dirty = true;
            }
        }
        values.len().min(self.cells.len())
    }
}
