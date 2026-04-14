use anyhow::Result;
use colored::Colorize;

use crate::bundle::Bundle;
use crate::diff;
use crate::snapshot;
use crate::tsv::AnnotatedTsv;

pub async fn run(dir: String, list: bool, snapshot_name: Option<String>, dry_run: bool) -> Result<()> {
    let bundle = Bundle::open(&dir)?;

    if list {
        let snapshots = snapshot::list_snapshots(&bundle)?;
        if snapshots.is_empty() {
            println!("No snapshots available.");
        } else {
            println!("Available snapshots (newest first):");
            for (i, name) in snapshots.iter().enumerate() {
                let marker = if i == 0 { " (latest)" } else { "" };
                println!("  {}{}", name, marker);
            }
        }
        return Ok(());
    }

    let snap_dir = if let Some(ref name) = snapshot_name {
        let path = bundle.snapshots_dir().join(name);
        if !path.exists() {
            anyhow::bail!(
                "Snapshot '{}' not found. Use `gg undo --in {} --list` to see available snapshots.",
                name,
                dir
            );
        }
        path
    } else {
        snapshot::latest_snapshot(&bundle)?
            .ok_or_else(|| anyhow::anyhow!("No snapshots available. Nothing to undo."))?
    };

    let snap_name = snap_dir
        .file_name()
        .unwrap()
        .to_string_lossy()
        .to_string();

    println!("Restoring snapshot: {}", snap_name.bold());

    // Show diff between current state and snapshot
    let mut total_changes = 0;
    for tab_entry in &bundle.manifest.tabs {
        let current_path = bundle.dir.join(&tab_entry.file);
        let snap_path = snap_dir.join(&tab_entry.file);

        if !current_path.exists() || !snap_path.exists() {
            continue;
        }

        let current = AnnotatedTsv::load(&current_path)?;
        let snapshot_state = AnnotatedTsv::load(&snap_path)?;
        let tab_diff = diff::diff_tabs(&current, &snapshot_state);

        if !tab_diff.is_empty() {
            total_changes += tab_diff.changes.len();
            diff::print_diff(&tab_diff);
            println!();
        }
    }

    if total_changes == 0 {
        println!("Current state matches snapshot. Nothing to undo.");
        return Ok(());
    }

    if dry_run {
        println!(
            "{} ({} change{} would be reverted)",
            "Dry run — no changes made.".yellow(),
            total_changes,
            if total_changes == 1 { "" } else { "s" }
        );
        return Ok(());
    }

    snapshot::restore_snapshot(&bundle, &snap_dir)?;
    println!(
        "\n✓ Restored {} change{} from snapshot {}",
        total_changes,
        if total_changes == 1 { "" } else { "s" },
        snap_name
    );

    Ok(())
}
