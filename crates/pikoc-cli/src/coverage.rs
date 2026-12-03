//! `pikoc test --coverage` (#70): merges what each test file's run counted into line and
//! branch coverage per source file, printed as a table and written as `coverage/lcov.info`.
//!
//! Each run writes `<pid>.counts` into the coverage directory: a first line naming its map
//! (`exe <path>`: the map is `<path>.covmap`; `map <path>`: the map itself), then one count
//! per counter. Each test file is a program of its own, so counters are merged by source
//! file and line; a branch by its line and its place among the branches on that line.

use pikoc_mir::coverage::{Counter, Map};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// One source file's coverage.
#[derive(Default, Debug, PartialEq, Eq)]
pub struct FileCoverage {
    /// Executable lines and how often they ran.
    pub lines: BTreeMap<u32, u64>,
    /// Branch ways, by (line, branch on that line, arm): how often each was taken.
    pub branches: BTreeMap<(u32, u32, u32), u64>,
}

impl FileCoverage {
    fn lines_hit(&self) -> usize {
        self.lines.values().filter(|&&n| n > 0).count()
    }

    fn branches_hit(&self) -> usize {
        self.branches.values().filter(|&&n| n > 0).count()
    }
}

/// Coverage by source file path.
pub type Report = BTreeMap<String, FileCoverage>;

/// Adds one run's counts (`counts[i]` for counter `i` of `map`) to `report`.
pub fn add_run(report: &mut Report, map: &Map, counts: &[u64]) {
    // A branch's place among the branches on its line, in this program.
    let mut on_line: BTreeMap<(u32, u32), BTreeMap<u32, u32>> = BTreeMap::new();
    for (i, c) in map.counters.iter().enumerate() {
        let n = counts.get(i).copied().unwrap_or(0);
        match c {
            Counter::Lines { file, lines } => {
                let Some(path) = map.files.get(*file as usize) else {
                    continue;
                };
                let fc = report.entry(path.clone()).or_default();
                for l in lines {
                    *fc.lines.entry(*l).or_insert(0) += n;
                }
            }
            Counter::Branch {
                file,
                line,
                branch,
                arm,
            } => {
                let Some(path) = map.files.get(*file as usize) else {
                    continue;
                };
                let places = on_line.entry((*file, *line)).or_default();
                let next = places.len() as u32;
                let k = *places.entry(*branch).or_insert(next);
                let fc = report.entry(path.clone()).or_default();
                *fc.branches.entry((*line, k, *arm)).or_insert(0) += n;
            }
        }
    }
}

/// Reads every `*.counts` file in `dir` (and its map) into a report.
pub fn collect(dir: &Path) -> Report {
    let mut report = Report::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return report;
    };
    let mut files: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "counts"))
        .collect();
    files.sort();
    for f in files {
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let mut lines = text.lines();
        let Some(head) = lines.next() else {
            continue;
        };
        let map_path = if let Some(exe) = head.strip_prefix("exe ") {
            PathBuf::from(format!("{exe}.covmap"))
        } else if let Some(m) = head.strip_prefix("map ") {
            PathBuf::from(m)
        } else {
            continue;
        };
        let Some(map) = std::fs::read_to_string(&map_path)
            .ok()
            .and_then(|t| Map::from_text(&t))
        else {
            continue;
        };
        let counts: Vec<u64> = lines.map(|l| l.trim().parse().unwrap_or(0)).collect();
        add_run(&mut report, &map, &counts);
    }
    report
}

/// `path` relative to `base` when it's inside it.
fn shown(path: &str, base: &Path) -> String {
    Path::new(path)
        .strip_prefix(base)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| path.to_string())
}

fn percent(hit: usize, all: usize) -> String {
    if all == 0 {
        "-".into()
    } else {
        format!("{:.1}%", 100.0 * hit as f64 / all as f64)
    }
}

/// The table printed after the test summary: lines and branches per file, and in all.
pub fn table(report: &Report, base: &Path) -> String {
    let rows: Vec<(String, usize, usize, usize, usize)> = report
        .iter()
        .map(|(f, c)| {
            (
                shown(f, base),
                c.lines_hit(),
                c.lines.len(),
                c.branches_hit(),
                c.branches.len(),
            )
        })
        .collect();
    let width = rows
        .iter()
        .map(|r| r.0.chars().count())
        .chain(["all files".len(), "file".len()])
        .max()
        .unwrap_or(4);
    let mut s = format!(
        "\ncoverage:\n  {:width$}  {:>16}  {:>16}\n",
        "file", "lines", "branches"
    );
    let line = |s: &mut String, name: &str, lh: usize, l: usize, bh: usize, b: usize| {
        let lines = format!("{lh}/{l} {:>6}", percent(lh, l));
        let branches = format!("{bh}/{b} {:>6}", percent(bh, b));
        s.push_str(&format!("  {name:width$}  {lines:>16}  {branches:>16}\n"));
    };
    let (mut tl, mut tlh, mut tb, mut tbh) = (0, 0, 0, 0);
    for (name, lh, l, bh, b) in &rows {
        line(&mut s, name, *lh, *l, *bh, *b);
        tlh += lh;
        tl += l;
        tbh += bh;
        tb += b;
    }
    if rows.len() > 1 {
        line(&mut s, "all files", tlh, tl, tbh, tb);
    }
    s
}

/// The report as an lcov tracefile (`SF`, `DA`, `BRDA`, `LF`/`LH`, `BRF`/`BRH`).
pub fn lcov(report: &Report) -> String {
    let mut s = String::new();
    for (f, c) in report {
        s.push_str("TN:\n");
        s.push_str(&format!("SF:{f}\n"));
        for ((line, k, arm), n) in &c.branches {
            // (A branch that never ran at all is `-` in lcov.)
            let taken = c.lines.get(line).copied().unwrap_or(0);
            if taken == 0 {
                s.push_str(&format!("BRDA:{line},{k},{arm},-\n"));
            } else {
                s.push_str(&format!("BRDA:{line},{k},{arm},{n}\n"));
            }
        }
        s.push_str(&format!(
            "BRF:{}\nBRH:{}\n",
            c.branches.len(),
            c.branches_hit()
        ));
        for (line, n) in &c.lines {
            s.push_str(&format!("DA:{line},{n}\n"));
        }
        s.push_str(&format!("LF:{}\nLH:{}\n", c.lines.len(), c.lines_hit()));
        s.push_str("end_of_record\n");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    fn map() -> Map {
        Map {
            files: vec!["/p/lib.pi".into()],
            counters: vec![
                Counter::Lines {
                    file: 0,
                    lines: vec![2],
                },
                Counter::Branch {
                    file: 0,
                    line: 2,
                    branch: 5,
                    arm: 0,
                },
                Counter::Branch {
                    file: 0,
                    line: 2,
                    branch: 5,
                    arm: 1,
                },
                Counter::Lines {
                    file: 0,
                    lines: vec![3],
                },
            ],
        }
    }

    #[test]
    fn runs_add_up_by_file_and_line() {
        let mut r = Report::new();
        add_run(&mut r, &map(), &[2, 2, 0, 0]);
        add_run(&mut r, &map(), &[1, 0, 1, 1]);
        let c = &r["/p/lib.pi"];
        assert_eq!(c.lines, BTreeMap::from([(2, 3), (3, 1)]));
        assert_eq!(c.branches, BTreeMap::from([((2, 0, 0), 2), ((2, 0, 1), 1)]));
        let t = table(&r, Path::new("/p"));
        assert!(t.contains("lib.pi"), "{t}");
        assert!(t.contains("2/2 100.0%"), "{t}");
        let l = lcov(&r);
        assert!(
            l.contains("SF:/p/lib.pi\n") && l.contains("BRDA:2,0,1,1\n") && l.contains("LH:2\n"),
            "{l}"
        );
    }

    #[test]
    fn lines_that_never_ran_count_as_missed() {
        let mut r = Report::new();
        add_run(&mut r, &map(), &[0, 0, 0, 0]);
        let c = &r["/p/lib.pi"];
        assert_eq!(c.lines_hit(), 0);
        assert!(lcov(&r).contains("BRDA:2,0,0,-\n"));
    }
}
