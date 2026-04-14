use anyhow::{Context, Result};
use chrono::Utc;
use sha2::{Digest, Sha256};

use crate::bundle::Bundle;
use crate::config::{Manifest, TabEntry};
use crate::sheets;

pub async fn run(id: Option<String>, out: Option<String>, existing: Option<String>) -> Result<()> {
    let has_out = out.is_some();
    let (spreadsheet_id, mut out_dir) = if let Some(ref dir) = existing {
        let bundle = Bundle::open(dir)?;
        (bundle.manifest.spreadsheet_id.clone(), dir.clone())
    } else {
        let id = id.ok_or_else(|| {
            anyhow::anyhow!(
                "Either --id <SPREADSHEET_ID> or --in <BUNDLE_DIR> is required.\n\
                 Use --id to pull a new sheet, or --in to re-pull an existing bundle."
            )
        })?;
        let dir = out.unwrap_or_else(|| id.clone());
        (id, dir)
    };

    println!("Pulling spreadsheet {}...", spreadsheet_id);
    let hub = sheets::create_hub().await?;
    let spreadsheet = sheets::fetch_spreadsheet(&hub, &spreadsheet_id).await?;

    let title = spreadsheet
        .properties
        .as_ref()
        .and_then(|p| p.title.as_deref())
        .unwrap_or("Untitled");

    if existing.is_none() && !has_out {
        out_dir = sanitize_dirname(title);
    }

    println!("Sheet title: {}", title);

    // Load or create config for style detection
    let config = if let Ok(bundle) = Bundle::open(&out_dir) {
        bundle.config
    } else {
        crate::config::GgConfig::default()
    };

    let sheet_list = spreadsheet.sheets.as_deref().unwrap_or(&[]);
    let mut tabs = Vec::new();
    let mut content_hash = Sha256::new();

    for sheet in sheet_list {
        let tsv = sheets::sheet_to_annotated_tsv(sheet, &config.styles);
        let tab_name = &tsv.meta.sheet_name;
        let file_path = format!("tabs/{}.tsv", tab_name);

        tabs.push(TabEntry {
            title: tab_name.clone(),
            sheet_id: tsv.meta.sheet_id,
            file: file_path,
        });

        let content = tsv.to_string_annotated();
        content_hash.update(content.as_bytes());

        // Write TSV file
        let tsv_path = std::path::Path::new(&out_dir).join("tabs").join(format!("{}.tsv", tab_name));
        std::fs::create_dir_all(tsv_path.parent().unwrap())?;
        std::fs::write(&tsv_path, &content)
            .with_context(|| format!("writing {}", tsv_path.display()))?;

        println!("  ✓ {} ({} rows × {} cols)", tab_name, tsv.meta.rows, tsv.meta.cols);
    }

    let hash = format!("sha256:{}", hex::encode(content_hash.finalize()));
    let url = format!(
        "https://docs.google.com/spreadsheets/d/{}/edit",
        spreadsheet_id
    );

    let manifest = Manifest {
        spreadsheet_id,
        spreadsheet_url: url,
        title: title.to_string(),
        pulled_at: Utc::now().to_rfc3339(),
        revision_hash: hash,
        tabs,
    };

    let bundle = Bundle::create(&out_dir, manifest)?;

    // Preserve existing config if re-pulling
    if existing.is_some() {
        bundle.config.save(&bundle.config_path())?;
    }

    println!(
        "\n✓ Pulled {} tab{} to {}/",
        bundle.manifest.tabs.len(),
        if bundle.manifest.tabs.len() == 1 { "" } else { "s" },
        out_dir
    );

    Ok(())
}

fn sanitize_dirname(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
        .collect()
}
