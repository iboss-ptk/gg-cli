use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::config::{GgConfig, Manifest, TabEntry};
use crate::tsv::AnnotatedTsv;

/// Represents a local bundle directory for a Google Sheet
pub struct Bundle {
    pub dir: PathBuf,
    pub manifest: Manifest,
    pub config: GgConfig,
}

impl Bundle {
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        let manifest = Manifest::load(&dir.join("manifest.toml"))
            .with_context(|| format!("Not a valid gg bundle: {}", dir.display()))?;
        let config = GgConfig::load(&dir.join("gg.toml"))?;
        Ok(Self {
            dir,
            manifest,
            config,
        })
    }

    pub fn create(dir: impl AsRef<Path>, manifest: Manifest) -> Result<Self> {
        let dir = dir.as_ref().to_path_buf();
        std::fs::create_dir_all(&dir)?;
        std::fs::create_dir_all(dir.join("tabs"))?;
        manifest.save(&dir.join("manifest.toml"))?;
        let config = GgConfig::default();
        config.save(&dir.join("gg.toml"))?;
        Ok(Self {
            dir,
            manifest,
            config,
        })
    }

    pub fn tabs_dir(&self) -> PathBuf {
        self.dir.join("tabs")
    }

    pub fn snapshots_dir(&self) -> PathBuf {
        self.dir.join(".snapshots")
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.dir.join("manifest.toml")
    }

    pub fn config_path(&self) -> PathBuf {
        self.dir.join("gg.toml")
    }

    pub fn load_tab(&self, tab_name: &str) -> Result<AnnotatedTsv> {
        let entry = self.find_tab(tab_name)?;
        AnnotatedTsv::load(&self.dir.join(&entry.file))
    }

    pub fn save_tab(&self, tab_name: &str, tsv: &AnnotatedTsv) -> Result<()> {
        let entry = self.find_tab(tab_name)?;
        tsv.save(&self.dir.join(&entry.file))
    }

    pub fn find_tab(&self, tab_name: &str) -> Result<TabEntry> {
        self.manifest
            .tabs
            .iter()
            .find(|t| t.title.eq_ignore_ascii_case(tab_name))
            .cloned()
            .ok_or_else(|| {
                let available: Vec<&str> = self.manifest.tabs.iter().map(|t| t.title.as_str()).collect();
                anyhow::anyhow!(
                    "Tab '{}' not found. Available tabs: {}",
                    tab_name,
                    available.join(", ")
                )
            })
    }

    pub fn save_manifest(&self) -> Result<()> {
        self.manifest.save(&self.manifest_path())
    }

    #[allow(dead_code)]
    pub fn save_config(&self) -> Result<()> {
        self.config.save(&self.config_path())
    }

    pub fn tab_names(&self) -> Vec<&str> {
        self.manifest.tabs.iter().map(|t| t.title.as_str()).collect()
    }

    /// Add a new tab entry to the manifest
    pub fn add_tab(&mut self, title: String, sheet_id: u64) -> Result<()> {
        let file = format!("tabs/{}.tsv", title);
        self.manifest.tabs.push(TabEntry {
            title,
            sheet_id,
            file,
        });
        self.save_manifest()
    }
}
