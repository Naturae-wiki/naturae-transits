//! Redelmeier's algorithm with incremental site perimeter.
//!
//! # The lattice and the forbidden half-space
//!
//! Cells live in a byte array holding a hypercube of side `L = 2·n_max + 3` (the
//! proposal's choice), with the origin at the centre. A cell is a linear offset; the six
//! (in 3D) neighbours are at `∓1, ∓L, ∓L²`. Every animal contains the origin, and the
//! origin is its smallest cell in the order "last coordinate first" (z, then y, then x):
//! the cells with `z < 0`, or `z = 0, y < 0`, or `z = 0, y = 0, x < 0` are **forbidden**.
//! They never join an animal, but they count in its perimeter when they touch it.
//!
//! Each byte holds `cnt` (bits 0–3: how many neighbours of the cell are in the animal),
//! `IN` (bit 4: the cell is in the animal) and `FORB` (bit 5: forbidden).
//!
//! # The untried set and the visit order
//!
//! The untried set is a stack. A node of the search tree is an animal `A` of size `n`
//! together with the stack slice `stack[0..top]`; its children are obtained by popping
//! the top cell `c` (so later siblings never see `c` again) and adding it. The child's
//! untried set is the rest of the parent's (`stack[0..top]`) plus the fresh cells pushed
//! above it. A descendant that pops one of the inherited cells overwrites part of the
//! parent's slice with its own pushes, so, as in Dodds' program, every popped cell is
//! kept on a second stack (`save`) after its subtree, and a node restores its whole
//! original slice from there when it is exhausted. When `c` is
//! added, its neighbours are examined in the order −x, −y, −z, (−w), +x, +y, +z, (+w); a
//! neighbour `u` is pushed iff its byte is zero *before* the update — not forbidden, not
//! in the animal, and with no neighbour in the animal. Then every neighbour's `cnt` is
//! incremented. This is exactly Redelmeier's marking: a free cell is "marked" iff it is
//! adjacent to the current animal, so a cell enters the untried set once along a branch.
//! Undoing `c` decrements the same counts and clears `IN`; the cells pushed for `c` are
//! simply abandoned above `top`.
//!
//! The order of the visit, hence the numbering of the prefixes of a split run, is fully
//! determined by this rule (pop from the top, push in the neighbour order above).
//!
//! # Incremental perimeter
//!
//! With `t(A)` the number of non-animal cells (forbidden or not) with `cnt > 0`, adding a
//! cell `c` gives
//!
//! `t(A ∪ {c}) = t(A) − [cnt(c) > 0] + free(c)`,  `free(c) = #{u ~ c : u ∉ A, cnt(u) = 0}`,
//!
//! since `c` leaves the perimeter (if it was in it) and exactly its neighbours that had no
//! neighbour in `A` enter it. Only small-integer sums and comparisons; nothing is
//! recomputed per animal.
//!
//! # Last levels in bulk
//!
//! At size `n_max − 1` every cell `u` of the untried set gives one child of size `n_max`
//! with perimeter `t − 1 + free(u)` (`u` is in the untried set, so `cnt(u) > 0`). Those
//! children are counted directly, without being added: the one-level version of the
//! Dodds trick (used when `split = n_max − 1`, and with `levels = 1`).
//!
//! By default ([`BULK_LEVELS`] = 2) a node `A` of size `n_max − 2` with untried set `S`
//! counts its children and grandchildren without changing the grid. Popping `u = S[i]`
//! gives the child `A ∪ {u}` (perimeter `t_A − 1 + free_A(u)`), whose untried set is
//! `S[..i]` plus the fresh neighbours of `u` (byte zero). Its children have perimeter
//! `t_A − 1 + free_A(u) − 1 + free_{A∪u}(v)`, and `free_{A∪u}` is `free_A` except:
//!
//! - an old cell `v ∈ S[..i]` loses one for each common neighbour `w` of `u` and `v` that
//!   is free for `A` (`w` now touches `u`); only cells at distance 2 from `u` have common
//!   neighbours, and a neighbour of `u` (distance 1) has none, the lattice being bipartite;
//! - a fresh cell `w` has `free_{A∪u}(w) = free_A(w)`: a neighbour of `w` cannot touch `u`
//!   (bipartite again), and `u` itself was not free (`cnt(u) > 0`).
//!
//! So `free_A` is computed once per cell of `S`, a histogram of it over `S[..i]` is kept
//! while `i` decreases, and each child costs a copy of that histogram plus the corrections
//! from the free neighbours of `u` and the fresh cells. Measured on `sc` (2026-12-10): the
//! perimeter path 1.3–1.4 times faster than one level, the count-only path 2.5–3.3 times.
//! Both give identical runs (`tests/engine.rs`), and the visit order of the levels at or
//! above the split is unchanged, so prefix numbers and reports are the same.
//!
//! # Index bounds (why the `grid[...]` and `stack[...]` accesses cannot fail)
//!
//! - An animal of size `m` lies within L1 distance `m − 1` of the origin, and its untried
//!   cells within distance `m`. The engine adds cells only to animals of size
//!   `m ≤ n_max − 1` (leaves of size `n_max` are counted, not built), so every cell that is
//!   added, or whose `free` is evaluated, is within distance `n_max − 1`, and every
//!   neighbour read or written is within `n_max` (the two-level count reads cells within
//!   distance 2 of an untried cell of a size-`(n_max − 2)` animal: also within `n_max`). The box reaches `n_max + 1` along every
//!   axis, so every `c ± stride` stays inside the array (one spare layer).
//! - The stack starts with one cell; the origin pushes at most `2d` cells and any other
//!   cell at most `2d − 1` (it has a neighbour in the animal). With at most `n_max` cells
//!   added along a branch the stack never holds more than `1 + 2d·n_max` cells. Every
//!   entry introduced along the branch is at any time either in the active stack or in
//!   the `save` area of exactly one node of the branch, so `save` has the same bound, and
//!   a node's restore reads exactly the `start[n]` entries it saved itself.
//! - Frame arrays are indexed by the current size `n ≤ n_max − 1`.
//! - Table cells are accessed with checked `get_mut`; perimeters are bounded by
//!   [`Lattice::max_perimeter`].

use crate::{Error, Lattice, MAX_N};

const CNT: u8 = 0x0F;
const IN: u8 = 0x10;
const FORB: u8 = 0x20;

/// The table `g(n, t)` of a run, `n = 0..=n_max`, `t = 0..=max_perimeter(n_max)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    /// The lattice.
    pub lattice: Lattice,
    /// Largest size counted.
    pub n_max: u32,
    row_len: usize,
    cells: Vec<u64>,
}

impl Table {
    fn new(lattice: Lattice, n_max: u32, row_len: usize) -> Result<Table, Error> {
        let len = (n_max as usize + 1)
            .checked_mul(row_len)
            .ok_or(Error::Internal("table size"))?;
        Ok(Table {
            lattice,
            n_max,
            row_len,
            cells: vec![0; len],
        })
    }

    /// `g(n, t)`; zero outside the table.
    pub fn get(&self, n: u32, t: u32) -> u64 {
        if n > self.n_max || t as usize >= self.row_len {
            return 0;
        }
        self.cells
            .get(n as usize * self.row_len + t as usize)
            .copied()
            .unwrap_or(0)
    }

    /// The row `g(n, ·)` indexed by `t` (empty if `n > n_max`).
    pub fn row(&self, n: u32) -> &[u64] {
        if n > self.n_max {
            return &[];
        }
        let start = n as usize * self.row_len;
        self.cells.get(start..start + self.row_len).unwrap_or(&[])
    }

    /// `Σ_t g(n, t)`, the number of animals of size `n`.
    pub fn total(&self, n: u32) -> Result<u64, Error> {
        self.row(n)
            .iter()
            .try_fold(0u64, |a, &x| a.checked_add(x).ok_or(Error::Overflow))
    }

    /// All rows widened to `u128`, indexed `[n][t]` (for sums over tasks and the series).
    pub fn to_u128_rows(&self) -> Vec<Vec<u128>> {
        (0..=self.n_max)
            .map(|n| self.row(n).iter().map(|&x| u128::from(x)).collect())
            .collect()
    }

    /// Adds `other` into `self` cell by cell (same lattice, `n_max` and row length).
    pub fn add(&mut self, other: &Table) -> Result<(), Error> {
        if self.lattice != other.lattice
            || self.n_max != other.n_max
            || self.row_len != other.row_len
        {
            return Err(Error::InvalidParams("tables of different shape".into()));
        }
        for (a, &b) in self.cells.iter_mut().zip(&other.cells) {
            *a = a.checked_add(b).ok_or(Error::Overflow)?;
        }
        Ok(())
    }

    fn row_mut(&mut self, n: usize) -> Result<&mut [u64], Error> {
        let start = n * self.row_len;
        self.cells
            .get_mut(start..start + self.row_len)
            .ok_or(Error::Internal("table row"))
    }

    fn bump(&mut self, n: usize, t: u32) -> Result<(), Error> {
        let i = n * self.row_len + t as usize;
        let slot = self
            .cells
            .get_mut(i)
            .ok_or(Error::Internal("table index"))?;
        *slot = slot.checked_add(1).ok_or(Error::Overflow)?;
        Ok(())
    }

    fn add_at(&mut self, n: usize, t: u32, k: u64) -> Result<(), Error> {
        let i = n * self.row_len + t as usize;
        let slot = self
            .cells
            .get_mut(i)
            .ok_or(Error::Internal("table index"))?;
        *slot = slot.checked_add(k).ok_or(Error::Overflow)?;
        Ok(())
    }
}

/// What one prefix (an animal of the split size) contributes, for spot checks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrefixTotal {
    /// `N_p`: animals of size `n_max` in the prefix's subtree.
    pub animals: u64,
    /// `T_p`: the sum of their perimeters.
    pub perimeter_sum: u64,
    /// Animals of every size `split..=n_max` in the subtree, the prefix included.
    pub nodes: u64,
}

/// The outcome of [`run_range`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RangeRun {
    /// `g(n, t)` for `n ≥ split`, summed over the completed prefixes (rows `< split` are 0).
    pub table: Table,
    /// One entry per completed prefix, in visit order.
    pub prefixes: Vec<PrefixTotal>,
    /// `false` if the node budget stopped the run; then `table`, `prefixes` and `nodes`
    /// cover exactly the first `prefixes.len()` prefixes of the range.
    pub complete: bool,
    /// Animals counted in `table` (`Σ_{n,t} g(n,t)`).
    pub nodes: u64,
}

/// Full enumeration: `g(n, t)` for `n = 1..=n_max`.
pub fn enumerate(lattice: Lattice, n_max: u32) -> Result<Table, Error> {
    let run = run_range(lattice, n_max, 1, 0, 1, None)?;
    Ok(run.table)
}

/// Counts animals by size only, without the perimeter (the same search, minus the
/// perimeter arithmetic). Returns `A(n)` for `n = 0..=n_max` (`A(0) = 0`).
pub fn count_animals(lattice: Lattice, n_max: u32) -> Result<Vec<u64>, Error> {
    count_animals_levels(lattice, n_max, BULK_LEVELS)
}

/// [`count_animals`] with `levels` (1 or 2) counted in bulk: for comparisons and benchmarks.
#[doc(hidden)]
pub fn count_animals_levels(lattice: Lattice, n_max: u32, levels: u32) -> Result<Vec<u64>, Error> {
    check_sizes(n_max, 1)?;
    let out = dispatch::<false>(lattice, n_max, 1, 0, 1, None, None, levels)?;
    (0..=n_max).map(|n| out.table.total(n)).collect()
}

/// Number of prefixes (animals) of size `k`, i.e. `A(k)`.
pub fn prefix_count(lattice: Lattice, k: u32) -> Result<u64, Error> {
    let counts = count_animals(lattice, k)?;
    counts
        .get(k as usize)
        .copied()
        .ok_or(Error::Internal("prefix count"))
}

/// The prefixes of size `k` in visit order, each as its cells (coordinates relative to
/// the origin, in the order they were added). Meant for documentation and tests: it keeps
/// every prefix in memory.
pub fn prefix_cells(lattice: Lattice, k: u32) -> Result<Vec<Vec<Vec<i32>>>, Error> {
    check_sizes(k, k)?;
    let mut cap = Vec::new();
    let all = prefix_count(lattice, k)?;
    dispatch::<false>(lattice, k, k, 0, all, None, Some(&mut cap), 1)?;
    Ok(cap)
}

/// Text form of [`prefix_cells`]: one prefix per line, cells as `x,y[,z[,w]]` separated
/// by spaces, in the order they were added.
pub fn prefix_text(prefixes: &[Vec<Vec<i32>>]) -> String {
    let mut out = String::new();
    for p in prefixes {
        let cells: Vec<String> = p
            .iter()
            .map(|c| c.iter().map(i32::to_string).collect::<Vec<_>>().join(","))
            .collect();
        out.push_str(&cells.join(" "));
        out.push('\n');
    }
    out
}

/// Enumerates the subtrees of the prefixes `first..first+count` (0-based visit order) of
/// size `split`, counting every animal of size `split..=n_max` in them by perimeter.
///
/// With `max_nodes = Some(b)` the run stops as soon as more than `b` animals have been
/// counted; it then reports `complete = false` and the exact contribution of the
/// prefixes finished before the stop (recomputed, so it never contains part of a subtree).
pub fn run_range(
    lattice: Lattice,
    n_max: u32,
    split: u32,
    first: u64,
    count: u64,
    max_nodes: Option<u64>,
) -> Result<RangeRun, Error> {
    run_range_levels(lattice, n_max, split, first, count, max_nodes, BULK_LEVELS)
}

/// [`run_range`] with `levels` (1 or 2) counted in bulk: for comparisons and benchmarks.
/// The result does not depend on `levels`.
#[doc(hidden)]
pub fn run_range_levels(
    lattice: Lattice,
    n_max: u32,
    split: u32,
    first: u64,
    count: u64,
    max_nodes: Option<u64>,
    levels: u32,
) -> Result<RangeRun, Error> {
    check_sizes(n_max, split)?;
    if !(1..=2).contains(&levels) {
        return Err(Error::InvalidParams(format!(
            "bulk levels {levels}: 1 or 2"
        )));
    }
    if count == 0 {
        return Err(Error::InvalidParams("count must be at least 1".into()));
    }
    first.checked_add(count).ok_or(Error::Overflow)?;
    let out = dispatch::<true>(lattice, n_max, split, first, count, max_nodes, None, levels)?;
    if out.complete {
        return Ok(out);
    }
    let done = out.prefixes.len() as u64;
    if done == 0 {
        return Ok(RangeRun {
            table: Table::new(lattice, n_max, out.table.row_len)?,
            prefixes: Vec::new(),
            complete: false,
            nodes: 0,
        });
    }
    let mut again = dispatch::<true>(lattice, n_max, split, first, done, None, None, levels)?;
    if !again.complete || again.prefixes != out.prefixes {
        return Err(Error::Internal("budget re-run differs"));
    }
    again.complete = false;
    Ok(again)
}

fn check_sizes(n_max: u32, split: u32) -> Result<(), Error> {
    if n_max == 0 || n_max > MAX_N {
        return Err(Error::InvalidParams(format!(
            "n_max must be in 1..={MAX_N}, got {n_max}"
        )));
    }
    if split == 0 || split > n_max {
        return Err(Error::InvalidParams(format!(
            "split must be in 1..=n_max, got {split}"
        )));
    }
    Ok(())
}

type Capture<'a> = Option<&'a mut Vec<Vec<Vec<i32>>>>;

#[allow(clippy::too_many_arguments)]
fn dispatch<const PERIM: bool>(
    lattice: Lattice,
    n_max: u32,
    split: u32,
    first: u64,
    count: u64,
    budget: Option<u64>,
    capture: Capture<'_>,
    levels: u32,
) -> Result<RangeRun, Error> {
    let r = (lattice, n_max, split, first, count, budget, levels);
    match lattice {
        Lattice::Sq => run::<2, PERIM>(r, capture),
        Lattice::Sc => run::<3, PERIM>(r, capture),
        Lattice::Hc4 => run::<4, PERIM>(r, capture),
    }
}

/// Levels counted in bulk by default (see "Last levels in bulk").
pub const BULK_LEVELS: u32 = 2;

/// The box and its neighbour offsets.
struct Grid<const D: usize> {
    cells: Vec<u8>,
    /// Neighbour offsets, −x, −y, ... then +x, +y, ...; only the first `2·D` are used.
    nbr: [isize; 8],
    origin: usize,
    side: usize,
    radius: usize,
}

impl<const D: usize> Grid<D> {
    fn new(n_max: u32) -> Result<Self, Error> {
        if !(2..=4).contains(&D) {
            return Err(Error::Internal("dimension"));
        }
        let radius = n_max as usize + 1;
        let side = 2 * radius + 1; // = 2·n_max + 3
        let mut strides = [0usize; 4];
        let mut s = 1usize;
        for slot in strides.iter_mut().take(D) {
            *slot = s;
            s = s.checked_mul(side).ok_or(Error::Overflow)?;
        }
        let total = s;
        let mut cells = vec![0u8; total];
        for (idx, cell) in cells.iter_mut().enumerate() {
            // Highest-order nonzero coordinate decides: negative → forbidden.
            let mut forbidden = false;
            for &st in strides.iter().take(D).rev() {
                let coord = (idx / st) % side;
                if coord != radius {
                    forbidden = coord < radius;
                    break;
                }
            }
            if forbidden {
                *cell = FORB;
            }
        }
        let mut nbr = [0isize; 8];
        for (i, &st) in strides.iter().take(D).enumerate() {
            let st = isize::try_from(st).map_err(|_| Error::Overflow)?;
            set(&mut nbr, i, -st)?;
            set(&mut nbr, D + i, st)?;
        }
        let origin = strides.iter().take(D).map(|&st| radius * st).sum();
        Ok(Grid {
            cells,
            nbr,
            origin,
            side,
            radius,
        })
    }

    /// Coordinates of a cell relative to the origin (x first).
    fn coords(&self, cell: usize) -> Vec<i32> {
        let mut out = Vec::with_capacity(D);
        let mut rest = cell;
        for _ in 0..D {
            let c = rest % self.side;
            rest /= self.side;
            let v = i64::try_from(c).unwrap_or(0) - i64::try_from(self.radius).unwrap_or(0);
            out.push(i32::try_from(v).unwrap_or(0));
        }
        out
    }
}

fn set(a: &mut [isize; 8], i: usize, v: isize) -> Result<(), Error> {
    *a.get_mut(i).ok_or(Error::Internal("neighbour table"))? = v;
    Ok(())
}

/// `free(c)`: neighbours of `c` outside the animal with no neighbour in the animal.
#[inline(always)]
#[allow(clippy::indexing_slicing)] // in range: see "Index bounds" in the module docs
fn free<const D: usize>(cells: &[u8], nbr: &[isize; 8], c: usize) -> u32 {
    let mut f = 0u32;
    for &o in &nbr[..2 * D] {
        f += u32::from(cells[c.wrapping_add_signed(o)] & (CNT | IN) == 0);
    }
    f
}

/// Adds `c` to the animal, pushing its fresh neighbours at `stack[p..]`; returns the new
/// stack height. `cnt` never exceeds `2·D ≤ 8`, so the increment never reaches `IN`.
#[inline(always)]
#[allow(clippy::indexing_slicing)] // in range: see "Index bounds" in the module docs
fn add<const D: usize>(
    cells: &mut [u8],
    nbr: &[isize; 8],
    stack: &mut [usize],
    c: usize,
    mut p: usize,
) -> usize {
    cells[c] |= IN;
    for &o in &nbr[..2 * D] {
        let u = c.wrapping_add_signed(o);
        let b = cells[u];
        if b == 0 {
            stack[p] = u;
            p += 1;
        }
        cells[u] = b + 1;
    }
    p
}

/// Undoes [`add`] (the pushed cells are abandoned above the caller's `top`).
#[inline(always)]
#[allow(clippy::indexing_slicing)] // in range: see "Index bounds" in the module docs
fn remove<const D: usize>(cells: &mut [u8], nbr: &[isize; 8], c: usize) {
    for &o in &nbr[..2 * D] {
        let u = c.wrapping_add_signed(o);
        cells[u] -= 1;
    }
    cells[c] &= !IN;
}

/// Scratch space of the two-level bulk count (see "Last levels in bulk").
struct Bulk2 {
    /// Per grid cell: 1 + its position in the untried set of the current node, or 0.
    pos: Vec<u32>,
    /// Per grid cell: how many corrections it received for the current child.
    dec: Vec<u8>,
    /// Per untried-set position: `free_A` of that cell.
    free_a: Vec<u8>,
    /// Cells whose `dec` is nonzero.
    touched: Vec<usize>,
}

impl Bulk2 {
    fn new(grid_len: usize, stack_cap: usize) -> Bulk2 {
        Bulk2 {
            pos: vec![0; grid_len],
            dec: vec![0; grid_len],
            free_a: vec![0; stack_cap],
            touched: Vec::with_capacity(64),
        }
    }

    /// Counts, for the node `A` of size `n_max − 2` with untried set `s` and perimeter
    /// `ta` (the grid holds `A`), all its children (size `n_max − 1`) and grandchildren
    /// (size `n_max`) by perimeter, without changing the grid. Returns
    /// `(children, grandchildren, Σ perimeters of the grandchildren)`.
    ///
    /// Bounds: free counts are at most `2·D ≤ 8`, so `hist` and `kids` have 9 bins and
    /// `grand` (indexed by the sum of two free counts) 17; a leaf's bin
    /// `free_A(v) − dec(v)` stays ≥ 0 because every correction removes a distinct free
    /// neighbour of `v` that `free_A(v)` counted; `dec ≤ 2`. Grid indices: `A` lies within
    /// L1 distance `n_max − 3` of the origin, `u ∈ s` within `n_max − 2`, its neighbours `w`
    /// within `n_max − 1` (their `free` reads cells within `n_max`), and the cells `v`
    /// next to `w` within `n_max`: inside the box (radius `n_max + 1`).
    #[allow(clippy::indexing_slicing)] // in range: see the bounds above
    fn count<const D: usize, const PERIM: bool>(
        &mut self,
        cells: &[u8],
        nbr: &[isize; 8],
        s: &[usize],
        ta: u32,
        table: &mut Table,
        n_max: usize,
    ) -> Result<(u64, u64, u64), Error> {
        let mut hist = [0u64; 9];
        if PERIM {
            for (i, &v) in s.iter().enumerate() {
                let f = free::<D>(cells, nbr, v) as u8;
                self.free_a[i] = f;
                self.pos[v] = i as u32 + 1;
                hist[f as usize] += 1;
            }
        } else {
            hist[0] = s.len() as u64;
        }
        // Children by f_u = free_A(u) (perimeter ta − 1 + f_u), grandchildren by
        // f_u + free_{A∪u}(leaf) (perimeter ta − 2 + that); flushed into the table once.
        let mut kids = [0u64; 9];
        let mut grand = [0u64; 17];
        for i in (0..s.len()).rev() {
            let u = s[i];
            // The child A ∪ {u}: its untried set is s[..i] plus the fresh neighbours of u.
            let fu = if PERIM {
                usize::from(self.free_a[i])
            } else {
                0
            };
            hist[fu] -= 1;
            kids[fu] += 1;
            let mut l = hist; // grandchildren from s[..i], by free_A of the added cell
            for &o in &nbr[..2 * D] {
                let w = u.wrapping_add_signed(o);
                let bw = cells[w];
                if bw & (CNT | IN) != 0 {
                    continue;
                }
                // w is free for A and not for A ∪ {u}: each old leaf v next to w loses it.
                if PERIM {
                    for &o2 in &nbr[..2 * D] {
                        let v = w.wrapping_add_signed(o2);
                        let p = self.pos[v] as usize;
                        if v != u && p != 0 && p <= i {
                            let f = usize::from(self.free_a[p - 1] - self.dec[v]);
                            l[f] -= 1;
                            l[f - 1] += 1;
                            if self.dec[v] == 0 {
                                self.touched.push(v);
                            }
                            self.dec[v] += 1;
                        }
                    }
                }
                if bw == 0 {
                    // A fresh cell of A ∪ {u}: free_{A∪u}(w) = free_A(w) (no common neighbour
                    // of w and u, and u itself was not free).
                    let f = if PERIM {
                        free::<D>(cells, nbr, w) as usize
                    } else {
                        0
                    };
                    l[f] += 1;
                }
            }
            for &v in &self.touched {
                self.dec[v] = 0;
            }
            self.touched.clear();
            for (g, &k) in grand[fu..fu + 9].iter_mut().zip(&l) {
                *g += k;
            }
        }
        // Flush: child perimeter ta − 1 + f, grandchild perimeter ta − 2 + f (u is untried,
        // so cnt(u) > 0; likewise for every leaf). Without the perimeter everything is t = 0.
        let base =
            |shift: usize, f: usize| -> usize { if PERIM { ta as usize + f - shift } else { 0 } };
        let mut n_kids = 0u64;
        for (f, &k) in kids.iter().enumerate() {
            if k > 0 {
                table.add_at(n_max - 1, base(1, f) as u32, k)?;
                n_kids += k;
            }
        }
        let (mut leaves, mut tsum) = (0u64, 0u64);
        for (f, &k) in grand.iter().enumerate() {
            if k > 0 {
                let t = base(2, f);
                table.add_at(n_max, t as u32, k)?;
                leaves = ck(leaves, k)?;
                tsum = ck(tsum, k.checked_mul(t as u64).ok_or(Error::Overflow)?)?;
            }
        }
        if n_kids != s.len() as u64 {
            return Err(Error::Internal("two-level bulk: children"));
        }
        if PERIM {
            for &v in s {
                self.pos[v] = 0;
            }
        }
        Ok((s.len() as u64, leaves, tsum))
    }
}

struct Acc {
    active: bool,
    start_nodes: u64,
    animals: u64,
    perimeter_sum: u64,
}

impl Acc {
    fn flush(&mut self, nodes: u64, out: &mut Vec<PrefixTotal>) {
        if self.active {
            out.push(PrefixTotal {
                animals: self.animals,
                perimeter_sum: self.perimeter_sum,
                nodes: nodes - self.start_nodes,
            });
        }
        self.active = false;
    }
}

fn ck(a: u64, b: u64) -> Result<u64, Error> {
    a.checked_add(b).ok_or(Error::Overflow)
}

/// The search proper. `PERIM = false` skips the perimeter (all animals go to `t = 0`).
#[allow(clippy::indexing_slicing)] // frame arrays indexed by n ≤ n_max − 1, stack by the bound in the module docs
fn run<const D: usize, const PERIM: bool>(
    (lattice, n_max, split, first, count, budget, levels): (
        Lattice,
        u32,
        u32,
        u64,
        u64,
        Option<u64>,
        u32,
    ),
    mut capture: Capture<'_>,
) -> Result<RangeRun, Error> {
    let mut grid = Grid::<D>::new(n_max)?;
    let nbr = grid.nbr;
    let row_len = if PERIM {
        lattice.max_perimeter(n_max) as usize + 1
    } else {
        1
    };
    let mut table = Table::new(lattice, n_max, row_len)?;
    let n_max = n_max as usize;
    let split = split as usize;
    let end = first.checked_add(count).ok_or(Error::Overflow)?;
    let bulk = n_max > split; // the bulk level n_max − 1 is at or below the split
    // Two levels in bulk: nodes of size n_max − 2 count their children and grandchildren.
    let bulk2 = levels >= 2 && n_max >= split + 2;

    let cap = 1 + 2 * D * n_max;
    let mut stack = vec![0usize; cap];
    let mut save = vec![0usize; cap];
    let mut sp = 0usize; // height of `save`
    let mut top = vec![0usize; n_max + 1];
    let mut start = vec![0usize; n_max + 1];
    let mut tt = vec![0u32; n_max + 1];
    let mut added = vec![0usize; n_max + 1];
    let mut b2 = if bulk2 {
        Bulk2::new(grid.cells.len(), cap)
    } else {
        Bulk2::new(0, 0)
    };
    let mut prefixes = Vec::new();
    let mut acc = Acc {
        active: false,
        start_nodes: 0,
        animals: 0,
        perimeter_sum: 0,
    };
    let mut nodes = 0u64;
    let mut prefix_idx = 0u64;
    let mut stopped = false;

    // Taken out of the grid so that `grid.coords` stays usable for the capture.
    let mut cell_vec = std::mem::take(&mut grid.cells);
    let cells = cell_vec.as_mut_slice();
    stack[0] = grid.origin;
    top[0] = 1;
    start[0] = 1;
    tt[0] = 0;
    let mut n = 0usize; // size of the current animal

    loop {
        if top[n] == 0 {
            // Node exhausted: restore its untried set from the cells it popped (they are
            // the last `start[n]` entries of `save`, most recent = bottom of the stack),
            // so that the parent finds its own entries intact (Dodds' second stack).
            let k = start[n];
            for (dst, src) in stack[..k].iter_mut().zip(save[sp - k..sp].iter().rev()) {
                *dst = *src;
            }
            sp -= k;
            if n == 0 {
                break;
            }
            let c = added[n];
            remove::<D>(cells, &nbr, c);
            n -= 1;
            save[sp] = c;
            sp += 1;
            continue;
        }
        top[n] -= 1;
        let c = stack[top[n]];
        let s = n + 1; // size of the child
        let tc = if PERIM {
            tt[n] + free::<D>(cells, &nbr, c) - u32::from(cells[c] & CNT != 0)
        } else {
            0
        };

        if s == split {
            let idx = prefix_idx;
            prefix_idx = ck(prefix_idx, 1)?;
            if idx >= end {
                break;
            }
            if idx < first {
                save[sp] = c;
                sp += 1;
                continue;
            }
            acc.flush(nodes, &mut prefixes);
            acc = Acc {
                active: true,
                start_nodes: nodes,
                animals: 0,
                perimeter_sum: 0,
            };
            if let Some(cap) = capture.as_deref_mut() {
                let mut animal: Vec<Vec<i32>> = (1..=n).map(|i| grid.coords(added[i])).collect();
                animal.push(grid.coords(c));
                cap.push(animal);
            }
        }

        if s >= split {
            table.bump(s, tc)?;
            nodes = ck(nodes, 1)?;
            if s == n_max {
                acc.animals = ck(acc.animals, 1)?;
                acc.perimeter_sum = ck(acc.perimeter_sum, u64::from(tc))?;
                save[sp] = c;
                sp += 1;
                if budget.is_some_and(|b| nodes > b) {
                    stopped = true;
                    break;
                }
                continue;
            }
            if bulk2 && s == n_max - 2 {
                let p = add::<D>(cells, &nbr, &mut stack, c, top[n]);
                let (kids, leaves, tsum) =
                    b2.count::<D, PERIM>(cells, &nbr, &stack[..p], tc, &mut table, n_max)?;
                remove::<D>(cells, &nbr, c);
                // As below: nothing under top[n] was written.
                save[sp] = c;
                sp += 1;
                nodes = ck(ck(nodes, kids)?, leaves)?;
                acc.animals = ck(acc.animals, leaves)?;
                acc.perimeter_sum = ck(acc.perimeter_sum, tsum)?;
                if budget.is_some_and(|b| nodes > b) {
                    stopped = true;
                    break;
                }
                continue;
            }
            if bulk && s == n_max - 1 {
                let p = add::<D>(cells, &nbr, &mut stack, c, top[n]);
                if PERIM {
                    let mut tsum = 0u64;
                    let row = table.row_mut(n_max)?;
                    for &u in &stack[..p] {
                        // u is untried, so cnt(u) > 0: t − 1 + free(u).
                        let tl = tc + free::<D>(cells, &nbr, u) - 1;
                        let slot = row
                            .get_mut(tl as usize)
                            .ok_or(Error::Internal("perimeter bound"))?;
                        *slot = slot.checked_add(1).ok_or(Error::Overflow)?;
                        tsum += u64::from(tl);
                    }
                    acc.perimeter_sum = ck(acc.perimeter_sum, tsum)?;
                } else {
                    table.add_at(n_max, 0, p as u64)?;
                }
                remove::<D>(cells, &nbr, c);
                // The leaves did not pop anything: stack[..top[n]] is intact (only
                // positions ≥ top[n], already popped by this node, were written).
                save[sp] = c;
                sp += 1;
                nodes = ck(nodes, p as u64)?;
                acc.animals = ck(acc.animals, p as u64)?;
                if budget.is_some_and(|b| nodes > b) {
                    stopped = true;
                    break;
                }
                continue;
            }
            if budget.is_some_and(|b| nodes > b) {
                stopped = true;
                break;
            }
        }

        // Descend into the child; `c` goes to `save` when the child is exhausted.
        let p = add::<D>(cells, &nbr, &mut stack, c, top[n]);
        added[s] = c;
        top[s] = p;
        start[s] = p;
        tt[s] = tc;
        n = s;
    }

    if !stopped {
        acc.flush(nodes, &mut prefixes);
        if prefix_idx < end {
            return Err(Error::RangeBeyondPrefixes {
                available: prefix_idx,
            });
        }
    }
    Ok(RangeRun {
        table,
        prefixes,
        complete: !stopped,
        nodes,
    })
}
