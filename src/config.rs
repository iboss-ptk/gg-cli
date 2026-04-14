use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

/// manifest.toml — machine state for a pulled spreadsheet bundle
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub spreadsheet_id: String,
    #[serde(default)]
    pub spreadsheet_url: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub pulled_at: String,
    #[serde(default)]
    pub revision_hash: String,
    #[serde(default)]
    pub tabs: Vec<TabEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TabEntry {
    pub title: String,
    pub sheet_id: u64,
    pub file: String,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self> {
        let content =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&content).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
        Ok(())
    }
}

/// gg.toml — user-owned semantic style rules and settings
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct GgConfig {
    #[serde(default)]
    pub styles: BTreeMap<String, StyleRule>,
    #[serde(default)]
    pub snapshots: Option<SnapshotConfig>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StyleRule {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fg: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_top: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub border_bottom: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotConfig {
    #[serde(default = "default_keep")]
    pub keep: usize,
}

fn default_keep() -> usize {
    10
}

impl GgConfig {
    pub fn load(path: &Path) -> Result<Self> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let content =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        toml::from_str(&content).with_context(|| format!("parsing {}", path.display()))
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        let content = toml::to_string_pretty(self)?;
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
        Ok(())
    }

    pub fn max_snapshots(&self) -> usize {
        self.snapshots
            .as_ref()
            .map(|s| s.keep)
            .unwrap_or(default_keep())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── Manifest roundtrip via save/load ────────────────────────

    #[test]
    fn test_manifest_save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.toml");

        let manifest = Manifest {
            spreadsheet_id: "abc123".into(),
            spreadsheet_url: "https://example.com".into(),
            title: "Test Sheet".into(),
            pulled_at: "2026-01-01T00:00:00Z".into(),
            revision_hash: "sha256:deadbeef".into(),
            tabs: vec![
                TabEntry {
                    title: "Tab1".into(),
                    sheet_id: 0,
                    file: "tabs/Tab1.tsv".into(),
                },
                TabEntry {
                    title: "Tab2".into(),
                    sheet_id: 42,
                    file: "tabs/Tab2.tsv".into(),
                },
            ],
        };
        manifest.save(&path).unwrap();
        let loaded = Manifest::load(&path).unwrap();

        assert_eq!(loaded.spreadsheet_id, "abc123");
        assert_eq!(loaded.title, "Test Sheet");
        assert_eq!(loaded.tabs.len(), 2);
        assert_eq!(loaded.tabs[0].title, "Tab1");
        assert_eq!(loaded.tabs[1].sheet_id, 42);
    }

    // ── Manifest with only required field ───────────────────────

    #[test]
    fn test_manifest_minimal_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.toml");
        std::fs::write(&path, "spreadsheet_id = \"minimal\"\n").unwrap();

        let loaded = Manifest::load(&path).unwrap();
        assert_eq!(loaded.spreadsheet_id, "minimal");
        assert_eq!(loaded.title, ""); // serde default
        assert_eq!(loaded.tabs.len(), 0); // serde default
        assert_eq!(loaded.pulled_at, "");
        assert_eq!(loaded.revision_hash, "");
    }

    // ── Manifest load missing file → error ──────────────────────

    #[test]
    fn test_manifest_load_missing_file() {
        let result = Manifest::load(Path::new("/nonexistent/manifest.toml"));
        assert!(result.is_err());
    }

    // ── Manifest load invalid TOML → error ──────────────────────

    #[test]
    fn test_manifest_load_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("manifest.toml");
        std::fs::write(&path, "this is not valid toml {{{{").unwrap();

        let result = Manifest::load(&path);
        assert!(result.is_err());
    }

    // ── GgConfig defaults when file missing ─────────────────────

    #[test]
    fn test_gg_config_load_missing_returns_default() {
        let config = GgConfig::load(Path::new("/nonexistent/gg.toml")).unwrap();
        assert!(config.styles.is_empty());
        assert!(config.snapshots.is_none());
        assert_eq!(config.max_snapshots(), 10);
    }

    // ── GgConfig roundtrip ──────────────────────────────────────

    #[test]
    fn test_gg_config_save_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gg.toml");

        let mut config = GgConfig::default();
        config.styles.insert(
            "error".into(),
            StyleRule {
                bg: Some("#ff0000".into()),
                fg: None,
                bold: None,
                italic: None,
                strikethrough: None,
                border_top: None,
                border_bottom: None,
            },
        );
        config.styles.insert(
            "header".into(),
            StyleRule {
                bg: Some("#4a86c8".into()),
                fg: Some("#ffffff".into()),
                bold: Some(true),
                italic: None,
                strikethrough: None,
                border_top: None,
                border_bottom: None,
            },
        );
        config.snapshots = Some(SnapshotConfig { keep: 5 });

        config.save(&path).unwrap();
        let loaded = GgConfig::load(&path).unwrap();

        assert_eq!(loaded.styles.len(), 2);
        assert_eq!(loaded.styles["error"].bg.as_deref(), Some("#ff0000"));
        assert_eq!(loaded.styles["header"].bold, Some(true));
        assert_eq!(loaded.max_snapshots(), 5);
    }

    // ── GgConfig empty file → default ───────────────────────────

    #[test]
    fn test_gg_config_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gg.toml");
        std::fs::write(&path, "").unwrap();

        let config = GgConfig::load(&path).unwrap();
        assert!(config.styles.is_empty());
        assert_eq!(config.max_snapshots(), 10);
    }

    // ── GgConfig invalid TOML → error ───────────────────────────

    #[test]
    fn test_gg_config_invalid_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gg.toml");
        std::fs::write(&path, "[[[broken").unwrap();

        assert!(GgConfig::load(&path).is_err());
    }

    // ── max_snapshots edge cases ────────────────────────────────

    #[test]
    fn test_max_snapshots_default() {
        let config = GgConfig::default();
        assert_eq!(config.max_snapshots(), 10);
    }

    #[test]
    fn test_max_snapshots_custom() {
        let config = GgConfig {
            snapshots: Some(SnapshotConfig { keep: 3 }),
            ..Default::default()
        };
        assert_eq!(config.max_snapshots(), 3);
    }

    #[test]
    fn test_max_snapshots_zero() {
        let config = GgConfig {
            snapshots: Some(SnapshotConfig { keep: 0 }),
            ..Default::default()
        };
        assert_eq!(config.max_snapshots(), 0);
    }

    // ── Snapshot config default from TOML ───────────────────────

    #[test]
    fn test_snapshot_config_default_keep_from_toml() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gg.toml");
        std::fs::write(&path, "[snapshots]\n").unwrap();

        let config = GgConfig::load(&path).unwrap();
        assert_eq!(config.max_snapshots(), 10);
    }

    // ── StyleRule optional fields ───────────────────────────────

    #[test]
    fn test_style_rule_all_none() {
        let rule = StyleRule {
            bg: None,
            fg: None,
            bold: None,
            italic: None,
            strikethrough: None,
            border_top: None,
            border_bottom: None,
        };
        let toml_str = toml::to_string(&rule).unwrap();
        // All None fields should be skipped
        assert_eq!(toml_str.trim(), "");
    }

    #[test]
    fn test_style_rule_all_set() {
        let rule = StyleRule {
            bg: Some("#ff0000".into()),
            fg: Some("#00ff00".into()),
            bold: Some(true),
            italic: Some(true),
            strikethrough: Some(true),
            border_top: Some("solid".into()),
            border_bottom: Some("dashed".into()),
        };
        let toml_str = toml::to_string(&rule).unwrap();
        let parsed: StyleRule = toml::from_str(&toml_str).unwrap();
        assert_eq!(parsed.bg.as_deref(), Some("#ff0000"));
        assert_eq!(parsed.bold, Some(true));
        assert_eq!(parsed.border_top.as_deref(), Some("solid"));
    }

    // ── Manifest save creates parent dirs ───────────────────────

    #[test]
    fn test_manifest_save_creates_parent_dirs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("deep").join("nested").join("manifest.toml");

        let manifest = Manifest {
            spreadsheet_id: "test".into(),
            spreadsheet_url: "".into(),
            title: "".into(),
            pulled_at: "".into(),
            revision_hash: "".into(),
            tabs: vec![],
        };
        manifest.save(&path).unwrap();
        assert!(path.exists());
    }
}
