use anyhow::Result;
use colored::Colorize;

use crate::bundle::Bundle;
use crate::diff;
use crate::snapshot;
use crate::tsv::AnnotatedTsv;

pub fn run(dir: String, tab: Option<String>) -> Result<()> {
    let bundle = Bundle::open(&dir)?;

    let snap = snapshot::latest_snapshot(&bundle)?;
    let snap_dir = match snap {
        Some(ref dir) => dir.clone(),
        None => {
            println!("No snapshots found — cannot compute diff.");
            println!("Changes are computed against the last snapshot created by `gg push`.");
            return Ok(());
        }
    };

    let snap_name = snap_dir.file_name().unwrap().to_string_lossy();
    println!("Diff against snapshot: {}\n", snap_name);

    let tabs: Vec<_> = if let Some(ref tab_name) = tab {
        bundle
            .manifest
            .tabs
            .iter()
            .filter(|t| t.title.eq_ignore_ascii_case(tab_name))
            .collect()
    } else {
        bundle.manifest.tabs.iter().collect()
    };

    if tabs.is_empty() {
        if let Some(ref tab_name) = tab {
            anyhow::bail!("Tab '{}' not found", tab_name);
        }
        println!("No tabs in bundle.");
        return Ok(());
    }

    let mut any_changes = false;
    for tab_entry in &tabs {
        let current_path = bundle.dir.join(&tab_entry.file);
        let snap_path = snap_dir.join(&tab_entry.file);

        if !current_path.exists() {
            println!("  {} {} (file missing)", "!".yellow(), tab_entry.title);
            continue;
        }

        let current = AnnotatedTsv::load(&current_path)?;
        let old = if snap_path.exists() {
            AnnotatedTsv::load(&snap_path)?
        } else {
            println!(
                "  {} {} (new tab, not in snapshot)",
                "+".green(),
                tab_entry.title.bold()
            );
            any_changes = true;
            continue;
        };

        let tab_diff = diff::diff_tabs(&old, &current);
        if !tab_diff.is_empty() {
            any_changes = true;
            diff::print_diff(&tab_diff);
            println!();
        }
    }

    if !any_changes {
        println!("No changes.");
    }

    Ok(())
}
