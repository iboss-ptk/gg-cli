use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use chrono::Utc;

use crate::bundle::Bundle;

/// Create a snapshot of the current bundle state
pub fn create_snapshot(bundle: &Bundle) -> Result<PathBuf> {
    let timestamp = Utc::now().format("%Y-%m-%dT%H-%M-%SZ").to_string();
    let snap_dir = bundle.snapshots_dir().join(&timestamp);
    std::fs::create_dir_all(&snap_dir)?;

    let snap_tabs = snap_dir.join("tabs");
    std::fs::create_dir_all(&snap_tabs)?;

    // Copy manifest
    let manifest_src = bundle.manifest_path();
    if manifest_src.exists() {
        std::fs::copy(&manifest_src, snap_dir.join("manifest.toml"))?;
    }

    // Copy all tab files
    let tabs_src = bundle.tabs_dir();
    if tabs_src.exists() {
        for entry in std::fs::read_dir(&tabs_src)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map(|e| e == "tsv").unwrap_or(false) {
                let dest = snap_tabs.join(path.file_name().unwrap());
                std::fs::copy(&path, &dest)?;
            }
        }
    }

    // Prune old snapshots
    prune_snapshots(bundle)?;

    Ok(snap_dir)
}

/// List available snapshots, newest first
pub fn list_snapshots(bundle: &Bundle) -> Result<Vec<String>> {
    let snap_dir = bundle.snapshots_dir();
    if !snap_dir.exists() {
        return Ok(vec![]);
    }

    let mut snapshots = Vec::new();
    for entry in std::fs::read_dir(&snap_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            if let Some(name) = entry.file_name().to_str() {
                snapshots.push(name.to_string());
            }
        }
    }

    snapshots.sort();
    snapshots.reverse();
    Ok(snapshots)
}

/// Get the path to the most recent snapshot
pub fn latest_snapshot(bundle: &Bundle) -> Result<Option<PathBuf>> {
    let snapshots = list_snapshots(bundle)?;
    Ok(snapshots
        .first()
        .map(|name| bundle.snapshots_dir().join(name)))
}

/// Restore a snapshot to the bundle's tabs directory
pub fn restore_snapshot(bundle: &Bundle, snapshot_dir: &Path) -> Result<()> {
    if !snapshot_dir.exists() {
        anyhow::bail!("Snapshot directory not found: {}", snapshot_dir.display());
    }

    let snap_tabs = snapshot_dir.join("tabs");
    if !snap_tabs.exists() {
        anyhow::bail!("Snapshot has no tabs directory: {}", snap_tabs.display());
    }

    // Replace tabs directory contents
    let dest_tabs = bundle.tabs_dir();
    // Remove existing TSV files
    if dest_tabs.exists() {
        for entry in std::fs::read_dir(&dest_tabs)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().map(|e| e == "tsv").unwrap_or(false) {
                std::fs::remove_file(&path)?;
            }
        }
    } else {
        std::fs::create_dir_all(&dest_tabs)?;
    }

    // Copy snapshot tabs
    for entry in std::fs::read_dir(&snap_tabs)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().map(|e| e == "tsv").unwrap_or(false) {
            let dest = dest_tabs.join(path.file_name().unwrap());
            std::fs::copy(&path, &dest)?;
        }
    }

    // Restore manifest if present
    let snap_manifest = snapshot_dir.join("manifest.toml");
    if snap_manifest.exists() {
        std::fs::copy(&snap_manifest, bundle.manifest_path())?;
    }

    Ok(())
}

fn prune_snapshots(bundle: &Bundle) -> Result<()> {
    let max = bundle.config.max_snapshots();
    let snapshots = list_snapshots(bundle)?;

    if snapshots.len() > max {
        for name in &snapshots[max..] {
            let path = bundle.snapshots_dir().join(name);
            std::fs::remove_dir_all(&path)
                .with_context(|| format!("removing old snapshot {}", path.display()))?;
        }
    }

    Ok(())
}
