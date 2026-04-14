use colored::Colorize;

use crate::tsv::{col_index_to_letter, AnnotatedTsv, Cell};

#[derive(Debug, Clone)]
pub enum CellChange {
    Added {
        cell_ref: String,
        new: Cell,
    },
    Removed {
        cell_ref: String,
        old: Cell,
    },
    Modified {
        cell_ref: String,
        old: Cell,
        new: Cell,
    },
}

#[derive(Debug, Clone)]
pub struct TabDiff {
    pub tab_name: String,
    pub changes: Vec<CellChange>,
}

impl TabDiff {
    pub fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }
}

/// Compute cell-level diff between two annotated TSV sheets
pub fn diff_tabs(old: &AnnotatedTsv, new: &AnnotatedTsv) -> TabDiff {
    let tab_name = new.meta.sheet_name.clone();
    let mut changes = Vec::new();

    let max_rows = old.rows.len().max(new.rows.len());
    let max_cols = old
        .rows
        .iter()
        .chain(new.rows.iter())
        .map(|r| r.len())
        .max()
        .unwrap_or(0);

    for row_idx in 0..max_rows {
        for col_idx in 0..max_cols {
            let cell_ref = format!("{}{}", col_index_to_letter(col_idx), row_idx + 2);
            let old_cell = old.rows.get(row_idx).and_then(|r| r.get(col_idx));
            let new_cell = new.rows.get(row_idx).and_then(|r| r.get(col_idx));

            match (old_cell, new_cell) {
                (None, Some(nc)) if !is_empty_cell(nc) => {
                    changes.push(CellChange::Added {
                        cell_ref,
                        new: nc.clone(),
                    });
                }
                (Some(oc), None) if !is_empty_cell(oc) => {
                    changes.push(CellChange::Removed {
                        cell_ref,
                        old: oc.clone(),
                    });
                }
                (Some(oc), Some(nc)) if oc != nc => {
                    changes.push(CellChange::Modified {
                        cell_ref,
                        old: oc.clone(),
                        new: nc.clone(),
                    });
                }
                _ => {}
            }
        }
    }

    TabDiff { tab_name, changes }
}

fn is_empty_cell(cell: &Cell) -> bool {
    cell.value.is_empty() && cell.formula.is_none() && cell.tags.is_empty()
}

/// Print a diff in a human-readable format
pub fn print_diff(diff: &TabDiff) {
    if diff.is_empty() {
        println!("  (no changes)");
        return;
    }

    println!(
        "  {} ({} change{})",
        diff.tab_name.bold(),
        diff.changes.len(),
        if diff.changes.len() == 1 { "" } else { "s" }
    );

    for change in &diff.changes {
        match change {
            CellChange::Added { cell_ref, new } => {
                println!(
                    "    {} {} → {}",
                    "+".green(),
                    cell_ref.cyan(),
                    format!("{new}").green()
                );
            }
            CellChange::Removed { cell_ref, old } => {
                println!(
                    "    {} {} → {}",
                    "-".red(),
                    cell_ref.cyan(),
                    format!("{old}").red()
                );
            }
            CellChange::Modified { cell_ref, old, new } => {
                println!(
                    "    {} {} {} → {}",
                    "~".yellow(),
                    cell_ref.cyan(),
                    format!("{old}").red(),
                    format!("{new}").green()
                );
            }
        }
    }
}

/// Generate (cell_ref, new_value) pairs for pushing to the Sheets API.
/// Returns both value-only changes and formula changes.
pub fn changes_to_api_updates(diff: &TabDiff) -> Vec<(String, String)> {
    let mut updates = Vec::new();
    for change in &diff.changes {
        match change {
            CellChange::Added { cell_ref, new } | CellChange::Modified { cell_ref, new, .. } => {
                let value = if let Some(ref formula) = new.formula {
                    format!("={formula}")
                } else {
                    new.value.clone()
                };
                updates.push((cell_ref.clone(), value));
            }
            CellChange::Removed { cell_ref, .. } => {
                updates.push((cell_ref.clone(), String::new()));
            }
        }
    }
    updates
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tsv::TsvMeta;

    fn make_tsv(rows: Vec<Vec<Cell>>) -> AnnotatedTsv {
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        AnnotatedTsv {
            meta: TsvMeta {
                sheet_name: "Sheet1".into(),
                sheet_id: 0,
                rows: rows.len(),
                cols,
                col_range: "".into(),
            },
            col_indices: (0..cols).map(col_index_to_letter).collect(),
            rows,
        }
    }

    // ── identical sheets → no changes ───────────────────────────

    #[test]
    fn test_diff_identical_sheets() {
        let tsv = make_tsv(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("1")],
        ]);
        let diff = diff_tabs(&tsv, &tsv);
        assert!(diff.is_empty());
        assert_eq!(diff.changes.len(), 0);
    }

    // ── both empty → no changes ─────────────────────────────────

    #[test]
    fn test_diff_both_empty() {
        let tsv = make_tsv(vec![]);
        let diff = diff_tabs(&tsv, &tsv);
        assert!(diff.is_empty());
    }

    // ── old empty, new has data → all Added ─────────────────────

    #[test]
    fn test_diff_old_empty_new_has_data() {
        let old = make_tsv(vec![]);
        let new = make_tsv(vec![vec![Cell::plain("hello")]]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Added { cell_ref, new } if cell_ref == "A2" && new.value == "hello"));
    }

    // ── new empty, old has data → all Removed ───────────────────

    #[test]
    fn test_diff_new_empty_old_has_data() {
        let old = make_tsv(vec![vec![Cell::plain("hello")]]);
        let new = make_tsv(vec![]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Removed { cell_ref, old } if cell_ref == "A2" && old.value == "hello"));
    }

    // ── value modification ──────────────────────────────────────

    #[test]
    fn test_diff_value_changed() {
        let old = make_tsv(vec![vec![Cell::plain("10")]]);
        let new = make_tsv(vec![vec![Cell::plain("20")]]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Modified { cell_ref, old, new } if cell_ref == "A2" && old.value == "10" && new.value == "20"));
    }

    // ── formula modification ────────────────────────────────────

    #[test]
    fn test_diff_formula_changed() {
        let old = make_tsv(vec![vec![Cell::with_formula("10", "A1+B1")]]);
        let new = make_tsv(vec![vec![Cell::with_formula("10", "A1*B1")]]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Modified { .. }));
    }

    // ── tag modification ────────────────────────────────────────

    #[test]
    fn test_diff_tag_changed() {
        let old = make_tsv(vec![vec![Cell::plain("x").with_tag("header")]]);
        let new = make_tsv(vec![vec![Cell::plain("x").with_tag("warning")]]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
    }

    #[test]
    fn test_diff_tag_added() {
        let old = make_tsv(vec![vec![Cell::plain("x")]]);
        let new = make_tsv(vec![vec![Cell::plain("x").with_tag("header")]]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
    }

    // ── jagged rows ─────────────────────────────────────────────

    #[test]
    fn test_diff_jagged_rows_wider_new() {
        let old = make_tsv(vec![vec![Cell::plain("1")]]);
        let new = make_tsv(vec![vec![Cell::plain("1"), Cell::plain("2")]]);
        let diff = diff_tabs(&old, &new);
        // old has no B2, new has B2="2" → Added
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Added { cell_ref, .. } if cell_ref == "B2"));
    }

    #[test]
    fn test_diff_jagged_rows_wider_old() {
        let old = make_tsv(vec![vec![Cell::plain("1"), Cell::plain("2")]]);
        let new = make_tsv(vec![vec![Cell::plain("1")]]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Removed { cell_ref, .. } if cell_ref == "B2"));
    }

    // ── empty cell handling ─────────────────────────────────────

    #[test]
    fn test_diff_empty_to_empty_no_change() {
        let old = make_tsv(vec![vec![Cell::plain("")]]);
        let new = make_tsv(vec![vec![Cell::plain("")]]);
        let diff = diff_tabs(&old, &new);
        assert!(diff.is_empty());
    }

    #[test]
    fn test_diff_none_to_empty_no_change() {
        // old has no row, new has an empty cell
        let old = make_tsv(vec![]);
        let new = make_tsv(vec![vec![Cell::plain("")]]);
        let diff = diff_tabs(&old, &new);
        // empty cell should not count as Added
        assert!(diff.is_empty());
    }

    // ── multi-row multi-col ─────────────────────────────────────

    #[test]
    fn test_diff_multiple_changes() {
        let old = make_tsv(vec![
            vec![Cell::plain("A"), Cell::plain("B")],
            vec![Cell::plain("1"), Cell::plain("2")],
            vec![Cell::plain("3"), Cell::plain("4")],
        ]);
        let new = make_tsv(vec![
            vec![Cell::plain("A"), Cell::plain("B")],
            vec![Cell::plain("1"), Cell::plain("99")], // B3 changed
            vec![Cell::plain("3"), Cell::plain("4")],
        ]);
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.changes.len(), 1);
        assert!(matches!(&diff.changes[0], CellChange::Modified { cell_ref, .. } if cell_ref == "B3"));
    }

    // ── tab_name comes from new ─────────────────────────────────

    #[test]
    fn test_diff_tab_name_from_new() {
        let old = make_tsv(vec![]);
        let mut new = make_tsv(vec![]);
        new.meta.sheet_name = "NewName".into();
        let diff = diff_tabs(&old, &new);
        assert_eq!(diff.tab_name, "NewName");
    }

    // ── changes_to_api_updates ──────────────────────────────────

    #[test]
    fn test_api_updates_value_change() {
        let diff = TabDiff {
            tab_name: "S".into(),
            changes: vec![CellChange::Modified {
                cell_ref: "A2".into(),
                old: Cell::plain("10"),
                new: Cell::plain("20"),
            }],
        };
        let updates = changes_to_api_updates(&diff);
        assert_eq!(updates, vec![("A2".into(), "20".into())]);
    }

    #[test]
    fn test_api_updates_formula_prefixed_with_equals() {
        let diff = TabDiff {
            tab_name: "S".into(),
            changes: vec![CellChange::Added {
                cell_ref: "B3".into(),
                new: Cell::with_formula("10", "A3*2"),
            }],
        };
        let updates = changes_to_api_updates(&diff);
        assert_eq!(updates, vec![("B3".into(), "=A3*2".into())]);
    }

    #[test]
    fn test_api_updates_removed_sends_empty() {
        let diff = TabDiff {
            tab_name: "S".into(),
            changes: vec![CellChange::Removed {
                cell_ref: "C5".into(),
                old: Cell::plain("gone"),
            }],
        };
        let updates = changes_to_api_updates(&diff);
        assert_eq!(updates, vec![("C5".into(), "".into())]);
    }

    #[test]
    fn test_api_updates_empty_diff() {
        let diff = TabDiff {
            tab_name: "S".into(),
            changes: vec![],
        };
        let updates = changes_to_api_updates(&diff);
        assert!(updates.is_empty());
    }

    #[test]
    fn test_api_updates_mixed_changes() {
        let diff = TabDiff {
            tab_name: "S".into(),
            changes: vec![
                CellChange::Added {
                    cell_ref: "A2".into(),
                    new: Cell::plain("new"),
                },
                CellChange::Removed {
                    cell_ref: "B2".into(),
                    old: Cell::plain("old"),
                },
                CellChange::Modified {
                    cell_ref: "C2".into(),
                    old: Cell::plain("before"),
                    new: Cell::with_formula("42", "SUM(A1:A10)"),
                },
            ],
        };
        let updates = changes_to_api_updates(&diff);
        assert_eq!(updates.len(), 3);
        assert_eq!(updates[0], ("A2".into(), "new".into()));
        assert_eq!(updates[1], ("B2".into(), "".into()));
        assert_eq!(updates[2], ("C2".into(), "=SUM(A1:A10)".into()));
    }
}
