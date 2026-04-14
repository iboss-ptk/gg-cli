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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GgConfig, Manifest, SnapshotConfig, TabEntry};

    fn make_test_bundle(dir: &std::path::Path) -> Bundle {
        std::fs::create_dir_all(dir.join("tabs")).unwrap();
        let manifest = Manifest {
            spreadsheet_id: "test_id".into(),
            spreadsheet_url: "".into(),
            title: "Test".into(),
            pulled_at: "".into(),
            revision_hash: "".into(),
            tabs: vec![TabEntry {
                title: "Sheet1".into(),
                sheet_id: 0,
                file: "tabs/Sheet1.tsv".into(),
            }],
        };
        manifest.save(&dir.join("manifest.toml")).unwrap();

        // Write a sample TSV
        std::fs::write(
            dir.join("tabs/Sheet1.tsv"),
            "## sheet: Sheet1\nA\n1\n",
        )
        .unwrap();

        let config = GgConfig::default();
        config.save(&dir.join("gg.toml")).unwrap();

        Bundle::open(dir).unwrap()
    }

    // ── list_snapshots on empty dir ─────────────────────────────

    #[test]
    fn test_list_snapshots_no_dir() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());
        // .snapshots doesn't exist yet
        let snaps = list_snapshots(&bundle).unwrap();
        assert!(snaps.is_empty());
    }

    #[test]
    fn test_list_snapshots_empty_dir() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());
        std::fs::create_dir_all(bundle.snapshots_dir()).unwrap();
        let snaps = list_snapshots(&bundle).unwrap();
        assert!(snaps.is_empty());
    }

    // ── create_snapshot creates correct structure ────────────────

    #[test]
    fn test_create_snapshot_structure() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        let snap_dir = create_snapshot(&bundle).unwrap();

        assert!(snap_dir.exists());
        assert!(snap_dir.join("tabs").exists());
        assert!(snap_dir.join("tabs/Sheet1.tsv").exists());
        assert!(snap_dir.join("manifest.toml").exists());
    }

    #[test]
    fn test_create_snapshot_appears_in_list() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        create_snapshot(&bundle).unwrap();

        let snaps = list_snapshots(&bundle).unwrap();
        assert_eq!(snaps.len(), 1);
    }

    #[test]
    fn test_create_multiple_snapshots() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        // Manually create snapshots with known timestamps
        for ts in ["2026-01-01T00-00-00Z", "2026-01-02T00-00-00Z", "2026-01-03T00-00-00Z"] {
            let snap = bundle.snapshots_dir().join(ts);
            std::fs::create_dir_all(snap.join("tabs")).unwrap();
            std::fs::write(snap.join("manifest.toml"), "spreadsheet_id = \"x\"\n").unwrap();
        }

        let snaps = list_snapshots(&bundle).unwrap();
        assert_eq!(snaps.len(), 3);
        // Newest first
        assert_eq!(snaps[0], "2026-01-03T00-00-00Z");
        assert_eq!(snaps[2], "2026-01-01T00-00-00Z");
    }

    // ── latest_snapshot ─────────────────────────────────────────

    #[test]
    fn test_latest_snapshot_none_when_empty() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());
        assert!(latest_snapshot(&bundle).unwrap().is_none());
    }

    #[test]
    fn test_latest_snapshot_returns_newest() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        for ts in ["2026-01-01T00-00-00Z", "2026-06-15T12-30-00Z"] {
            let snap = bundle.snapshots_dir().join(ts);
            std::fs::create_dir_all(snap.join("tabs")).unwrap();
        }

        let latest = latest_snapshot(&bundle).unwrap().unwrap();
        assert!(latest.ends_with("2026-06-15T12-30-00Z"));
    }

    // ── restore_snapshot ────────────────────────────────────────

    #[test]
    fn test_restore_snapshot_replaces_tabs() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        // Create a snapshot with original content
        let snap = bundle.snapshots_dir().join("snap1");
        std::fs::create_dir_all(snap.join("tabs")).unwrap();
        std::fs::write(snap.join("tabs/Sheet1.tsv"), "## sheet: Sheet1\nA\nORIGINAL\n").unwrap();
        std::fs::write(snap.join("manifest.toml"), "spreadsheet_id = \"x\"\n").unwrap();

        // Modify the current bundle
        std::fs::write(
            dir.path().join("tabs/Sheet1.tsv"),
            "## sheet: Sheet1\nA\nMODIFIED\n",
        )
        .unwrap();

        // Restore
        restore_snapshot(&bundle, &snap).unwrap();

        let content = std::fs::read_to_string(dir.path().join("tabs/Sheet1.tsv")).unwrap();
        assert!(content.contains("ORIGINAL"));
        assert!(!content.contains("MODIFIED"));
    }

    #[test]
    fn test_restore_snapshot_missing_dir_errors() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        let result = restore_snapshot(&bundle, Path::new("/nonexistent/snap"));
        assert!(result.is_err());
    }

    #[test]
    fn test_restore_snapshot_missing_tabs_dir_errors() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        let snap = bundle.snapshots_dir().join("bad_snap");
        std::fs::create_dir_all(&snap).unwrap();
        // No tabs/ subdirectory

        let result = restore_snapshot(&bundle, &snap);
        assert!(result.is_err());
    }

    #[test]
    fn test_restore_cleans_old_tsvs() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        // Add an extra TSV that doesn't exist in snapshot
        std::fs::write(dir.path().join("tabs/Extra.tsv"), "extra").unwrap();

        let snap = bundle.snapshots_dir().join("snap1");
        std::fs::create_dir_all(snap.join("tabs")).unwrap();
        std::fs::write(snap.join("tabs/Sheet1.tsv"), "restored").unwrap();

        restore_snapshot(&bundle, &snap).unwrap();

        // Extra.tsv should be removed
        assert!(!dir.path().join("tabs/Extra.tsv").exists());
        // Sheet1.tsv should be restored
        assert!(dir.path().join("tabs/Sheet1.tsv").exists());
    }

    #[test]
    fn test_restore_preserves_non_tsv_files() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        // Add a non-TSV file
        std::fs::write(dir.path().join("tabs/notes.txt"), "keep me").unwrap();

        let snap = bundle.snapshots_dir().join("snap1");
        std::fs::create_dir_all(snap.join("tabs")).unwrap();
        std::fs::write(snap.join("tabs/Sheet1.tsv"), "restored").unwrap();

        restore_snapshot(&bundle, &snap).unwrap();

        // non-TSV file should survive
        assert!(dir.path().join("tabs/notes.txt").exists());
    }

    // ── pruning ─────────────────────────────────────────────────

    #[test]
    fn test_prune_respects_keep_limit() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("tabs")).unwrap();

        let manifest = Manifest {
            spreadsheet_id: "test".into(),
            spreadsheet_url: "".into(),
            title: "".into(),
            pulled_at: "".into(),
            revision_hash: "".into(),
            tabs: vec![],
        };
        manifest.save(&dir.path().join("manifest.toml")).unwrap();

        let mut config = GgConfig::default();
        config.snapshots = Some(SnapshotConfig { keep: 2 });
        config.save(&dir.path().join("gg.toml")).unwrap();

        let bundle = Bundle::open(dir.path()).unwrap();

        // Create 4 snapshots
        for ts in [
            "2026-01-01T00-00-00Z",
            "2026-01-02T00-00-00Z",
            "2026-01-03T00-00-00Z",
            "2026-01-04T00-00-00Z",
        ] {
            let snap = bundle.snapshots_dir().join(ts);
            std::fs::create_dir_all(snap.join("tabs")).unwrap();
        }

        prune_snapshots(&bundle).unwrap();

        let remaining = list_snapshots(&bundle).unwrap();
        assert_eq!(remaining.len(), 2);
        // The 2 newest should remain
        assert_eq!(remaining[0], "2026-01-04T00-00-00Z");
        assert_eq!(remaining[1], "2026-01-03T00-00-00Z");
    }

    #[test]
    fn test_prune_no_op_when_under_limit() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        create_snapshot(&bundle).unwrap();

        // Default keep=10, only 1 snapshot → no pruning
        let snaps_before = list_snapshots(&bundle).unwrap().len();
        prune_snapshots(&bundle).unwrap();
        let snaps_after = list_snapshots(&bundle).unwrap().len();
        assert_eq!(snaps_before, snaps_after);
    }

    // ── snapshot only copies .tsv files ─────────────────────────

    #[test]
    fn test_snapshot_ignores_non_tsv() {
        let dir = tempfile::tempdir().unwrap();
        let bundle = make_test_bundle(dir.path());

        // Add a non-TSV file to tabs/
        std::fs::write(dir.path().join("tabs/notes.txt"), "not a tsv").unwrap();

        let snap_dir = create_snapshot(&bundle).unwrap();

        assert!(snap_dir.join("tabs/Sheet1.tsv").exists());
        assert!(!snap_dir.join("tabs/notes.txt").exists());
    }
}
