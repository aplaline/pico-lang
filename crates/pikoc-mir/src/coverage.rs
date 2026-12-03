//! `pikoc test --coverage` (#70): counters in the program's own code.
//!
//! Every basic block of a user function (not the core library's or a `std/` module's, not a
//! `*.test.pi` file's) that has a source line starts with a counter: the block's code moves
//! to a new block, and the block itself becomes a `CovHit` call that continues there, so its
//! predecessors don't change. Each edge of a `Branch` gets a counter of its own (a new block
//! between the branch and its target), which counts exactly how often each way was taken.
//! The [`Map`] says which source lines and branches each counter stands for.

use crate::mir::{BasicBlock, BlockId, Callee, Const, Loc, Operand, Program, Terminator};
use pikoc_sema::IntTy;
use pikoc_sema::hir::Builtin;

/// What a counter stands for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Counter {
    /// A block: its source lines (in file `file`, an index into [`Map::files`]).
    Lines { file: u32, lines: Vec<u32> },
    /// One way of a branch: branch `branch` (numbered per file) at `line`, `arm` 0 (taken)
    /// or 1 (not taken).
    Branch {
        file: u32,
        line: u32,
        branch: u32,
        arm: u32,
    },
}

/// The counters of an instrumented program, by id.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Map {
    /// The source files (paths), by index.
    pub files: Vec<String>,
    pub counters: Vec<Counter>,
}

impl Map {
    /// The map as text: `F <path>` per file, then per counter `L <file> <line> …` or
    /// `B <file> <line> <branch> <arm>`.
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        for f in &self.files {
            s.push_str(&format!("F {f}\n"));
        }
        for c in &self.counters {
            match c {
                Counter::Lines { file, lines } => {
                    s.push_str(&format!("L {file}"));
                    for l in lines {
                        s.push_str(&format!(" {l}"));
                    }
                    s.push('\n');
                }
                Counter::Branch {
                    file,
                    line,
                    branch,
                    arm,
                } => s.push_str(&format!("B {file} {line} {branch} {arm}\n")),
            }
        }
        s
    }

    /// Reads [`Map::to_text`]'s form back (`None` if it isn't one).
    pub fn from_text(text: &str) -> Option<Map> {
        let mut m = Map::default();
        for line in text.lines() {
            let (kind, rest) = line.split_once(' ')?;
            match kind {
                "F" => m.files.push(rest.to_string()),
                "L" => {
                    let mut it = rest.split(' ').map(|n| n.parse::<u32>());
                    let file = it.next()?.ok()?;
                    let lines = it.collect::<Result<Vec<_>, _>>().ok()?;
                    m.counters.push(Counter::Lines { file, lines });
                }
                "B" => {
                    let n = rest
                        .split(' ')
                        .map(|n| n.parse::<u32>())
                        .collect::<Result<Vec<_>, _>>()
                        .ok()?;
                    let [file, line, branch, arm] = n[..] else {
                        return None;
                    };
                    m.counters.push(Counter::Branch {
                        file,
                        line,
                        branch,
                        arm,
                    });
                }
                _ => return None,
            }
        }
        Some(m)
    }
}

/// Whether file `path` is the program's own code (counted): not the standard library's, not
/// a test file.
pub fn counted_file(path: &str, stdlib: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('<')
        && !path.ends_with(".test.pi")
        && (stdlib.is_empty() || !path.starts_with(stdlib))
}

/// One function's planned counters: its index; (block, counter) per counted block; (block,
/// edge, counter) per branch edge (edge: a `Branch`'s then (0) or else (1), a `Switch`'s case
/// or, last, its otherwise).
type Plan = (usize, Vec<(usize, usize)>, Vec<(usize, usize, usize)>);

/// Adds the counters to `p`'s user functions (`counted` says which of `p.files` are the
/// program's own) and returns what they stand for.
pub fn instrument(p: &mut Program, counted: impl Fn(&str) -> bool) -> Map {
    let counted: Vec<bool> = p.files.iter().map(|f| counted(f)).collect();
    let mut map = Map {
        files: p.files.clone(),
        counters: Vec::new(),
    };
    // Branch numbers, per file.
    let mut branches = vec![0u32; p.files.len()];
    // Planned edits per function: (block, counter) for blocks; (block, which edge, counter)
    // for branch edges. Ids are given first, so every hit can pass the total.
    let mut plans: Vec<Plan> = Vec::new();
    for (fi, f) in p.fns.iter().enumerate() {
        // (`library` is also every imported module of the program's own: only `track_caller`
        // says core library or `std/`.)
        if f.track_caller {
            continue;
        }
        let handlers: std::collections::HashSet<usize> = f
            .blocks
            .iter()
            .filter_map(|b| match b.term {
                Terminator::Guard { handler, .. } => Some(handler.0 as usize),
                _ => None,
            })
            .collect();
        let mut blocks = Vec::new();
        let mut edges = Vec::new();
        for (bi, b) in f.blocks.iter().enumerate() {
            if handlers.contains(&bi) {
                continue;
            }
            let locs = block_locs(b);
            let Some(first) = locs.first().copied() else {
                continue;
            };
            let file = first.file as usize;
            if !counted.get(file).copied().unwrap_or(false) {
                continue;
            }
            let mut lines: Vec<u32> = locs
                .iter()
                .filter(|l| l.file as usize == file && l.line > 0)
                .map(|l| l.line)
                .collect();
            lines.sort_unstable();
            lines.dedup();
            if lines.is_empty() {
                continue;
            }
            blocks.push((bi, map.counters.len()));
            map.counters.push(Counter::Lines {
                file: file as u32,
                lines,
            });
            let ways = match &b.term {
                Terminator::Branch { .. } => 2,
                // (A `match` on an enum: each variant is a way, #53.)
                // (Its `otherwise` is unreachable after an exhaustive match: not counted.)
                Terminator::Switch { cases, .. } => cases.len(),
                _ => 0,
            };
            if ways > 0 {
                let line = locs.last().map_or(0, |l| l.line);
                let branch = branches[file];
                branches[file] += 1;
                for arm in 0..ways as u32 {
                    edges.push((bi, arm as usize, map.counters.len()));
                    map.counters.push(Counter::Branch {
                        file: file as u32,
                        line,
                        branch,
                        arm,
                    });
                }
            }
        }
        if !blocks.is_empty() {
            plans.push((fi, blocks, edges));
        }
    }
    let total = map.counters.len() as i128;
    let hit = |id: usize, next: BlockId, loc: Loc| Terminator::Call {
        callee: Callee::Builtin(Builtin::CovHit),
        args: vec![
            Operand::Const(Const::Int(id as i128, IntTy::I64)),
            Operand::Const(Const::Int(total, IntTy::I64)),
        ],
        dest: None,
        next,
        loc,
    };
    for (fi, blocks, edges) in plans {
        let f = &mut p.fns[fi];
        // Branch edges first (they retarget the branch, which then moves with its block).
        for (bi, way, id) in edges {
            let Some(target) = edge_target(&mut f.blocks[bi].term, way).map(|t| *t) else {
                continue;
            };
            let edge = BlockId(f.blocks.len() as u32);
            f.blocks.push(BasicBlock {
                term_loc: Default::default(),
                stmts: Vec::new(),
                term: hit(id, target, Loc::default()),
            });
            if let Some(t) = edge_target(&mut f.blocks[bi].term, way) {
                *t = edge;
            }
        }
        for (bi, id) in blocks {
            let body = BlockId(f.blocks.len() as u32);
            let loc = block_locs(&f.blocks[bi])
                .first()
                .copied()
                .unwrap_or_default();
            let old = std::mem::replace(
                &mut f.blocks[bi],
                BasicBlock {
                    term_loc: Default::default(),
                    stmts: Vec::new(),
                    term: hit(id, body, loc),
                },
            );
            f.blocks.push(old);
        }
    }
    map
}

/// Where way `way` of a `Branch` or `Switch` goes (see [`Plan`]).
fn edge_target(t: &mut Terminator, way: usize) -> Option<&mut BlockId> {
    match t {
        Terminator::Branch { then, else_, .. } => match way {
            0 => Some(then),
            1 => Some(else_),
            _ => None,
        },
        Terminator::Switch {
            cases, otherwise, ..
        } => {
            let n = cases.len();
            if way < n {
                Some(&mut cases[way].1)
            } else if way == n {
                Some(otherwise)
            } else {
                None
            }
        }
        _ => None,
    }
}

/// The source positions of a block's code, in order.
fn block_locs(b: &BasicBlock) -> Vec<Loc> {
    let mut v: Vec<Loc> = b
        .stmts
        .iter()
        .map(|s| s.loc)
        .filter(|l| l.line > 0)
        .collect();
    match &b.term {
        Terminator::Call { loc, .. }
        | Terminator::TailCall { loc, .. }
        | Terminator::Panic { loc, .. }
            if loc.line > 0 =>
        {
            v.push(*loc)
        }
        _ => {}
    }
    if b.term_loc.line > 0 {
        v.push(b.term_loc);
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_round_trip_as_text() {
        let m = Map {
            files: vec!["a.pi".into(), "b c.pi".into()],
            counters: vec![
                Counter::Lines {
                    file: 0,
                    lines: vec![3, 4],
                },
                Counter::Branch {
                    file: 1,
                    line: 7,
                    branch: 0,
                    arm: 1,
                },
            ],
        };
        assert_eq!(Map::from_text(&m.to_text()), Some(m));
    }

    #[test]
    fn only_the_programs_own_files_count() {
        assert!(counted_file("/w/src/a.pi", "/w/stdlib/"));
        assert!(!counted_file("/w/stdlib/std/fs.pi", "/w/stdlib/"));
        assert!(!counted_file("/w/src/a.test.pi", "/w/stdlib/"));
        assert!(!counted_file("<core>", ""));
    }
}
