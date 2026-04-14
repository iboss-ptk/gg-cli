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
