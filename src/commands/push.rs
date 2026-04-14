use std::io::{self, Write};

use anyhow::Result;
use colored::Colorize;

use crate::bundle::Bundle;
use crate::diff;
use crate::sheets;
use crate::snapshot;
use crate::tsv::AnnotatedTsv;

pub async fn run(dir: String, dry_run: bool, yes: bool) -> Result<()> {
    let bundle = Bundle::open(&dir)?;

    println!("Comparing local changes in {}/ ...", dir);

    // Load current local tabs and compute diffs against last-pulled state
    let mut all_diffs = Vec::new();
    let mut total_changes = 0;

    for tab_entry in &bundle.manifest.tabs {
        let tab_path = bundle.dir.join(&tab_entry.file);
        if !tab_path.exists() {
            continue;
        }

        let current = AnnotatedTsv::load(&tab_path)?;

        // Check for snapshot to diff against, otherwise diff against self (no changes)
        let snap = snapshot::latest_snapshot(&bundle)?;
        let old = if let Some(ref snap_dir) = snap {
            let snap_tab = snap_dir.join(&tab_entry.file);
            if snap_tab.exists() {
                AnnotatedTsv::load(&snap_tab)?
            } else {
                current.clone()
            }
        } else {
            current.clone()
        };

        let tab_diff = diff::diff_tabs(&old, &current);
        total_changes += tab_diff.changes.len();
        all_diffs.push(tab_diff);
    }

    if total_changes == 0 {
        println!("No changes to push.");
        return Ok(());
    }

    println!(
        "\n{} total change{} across {} tab{}:\n",
        total_changes.to_string().bold(),
        if total_changes == 1 { "" } else { "s" },
        all_diffs.iter().filter(|d| !d.is_empty()).count(),
        if all_diffs.iter().filter(|d| !d.is_empty()).count() == 1 {
            ""
        } else {
            "s"
        }
    );

    for d in &all_diffs {
        if !d.is_empty() {
            diff::print_diff(d);
            println!();
        }
    }

    if dry_run {
        println!("{}", "Dry run — no changes pushed.".yellow());
        return Ok(());
    }

    if !yes {
        print!("Push these changes? [y/N] ");
        io::stdout().flush()?;
        let mut input = String::new();
        io::stdin().read_line(&mut input)?;
        if !input.trim().eq_ignore_ascii_case("y") {
            println!("Aborted.");
            return Ok(());
        }
    }

    // Create pre-push snapshot
    println!("Creating pre-push snapshot...");
    let snap_path = snapshot::create_snapshot(&bundle)?;
    println!(
        "  ✓ Snapshot saved to {}",
        snap_path.file_name().unwrap().to_string_lossy()
    );

    // Push changes via API
    println!("Pushing changes to Google Sheets...");
    let hub = sheets::create_hub().await?;

    for d in &all_diffs {
        if d.is_empty() {
            continue;
        }
        let updates = diff::changes_to_api_updates(d);
        let value_ranges = sheets::build_value_ranges(&d.tab_name, &updates);
        sheets::push_changes(&hub, &bundle.manifest.spreadsheet_id, value_ranges).await?;
        println!("  ✓ {} ({} cells updated)", d.tab_name, updates.len());
    }

    println!("\n✓ Push complete.");
    Ok(())
}
