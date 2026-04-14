use anyhow::{Context, Result};

use crate::bundle::Bundle;
use crate::tsv::{col_index_to_letter, AnnotatedTsv, Cell, TsvMeta};

pub fn run(into: String, tab: String, from: String, create_if_missing: bool) -> Result<()> {
    let mut bundle = Bundle::open(&into)?;

    let tab_exists = bundle.find_tab(&tab).is_ok();

    if !tab_exists && !create_if_missing {
        anyhow::bail!(
            "Tab '{}' not found. Use --create-if-missing to create it.\n\
             Available tabs: {}",
            tab,
            bundle.tab_names().join(", ")
        );
    }

    let from_ext = std::path::Path::new(&from)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    let tsv = match from_ext.as_str() {
        "csv" => import_csv(&from, &tab)?,
        "json" => import_json(&from, &tab)?,
        "tsv" => {
            AnnotatedTsv::load(std::path::Path::new(&from))?
        }
        _ => anyhow::bail!(
            "Unsupported import format: .{}. Use .csv, .json, or .tsv",
            from_ext
        ),
    };

    if !tab_exists {
        let next_id = bundle
            .manifest
            .tabs
            .iter()
            .map(|t| t.sheet_id)
            .max()
            .unwrap_or(0)
            + 1;
        bundle.add_tab(tab.clone(), next_id)?;
        println!("Created new tab: {}", tab);
    }

    bundle.save_tab(&tab, &tsv)?;
    println!(
        "✓ Imported {} rows × {} cols from '{}' into tab '{}'",
        tsv.rows.len(),
        tsv.col_indices.len(),
        from,
        tab
    );

    Ok(())
}

fn import_csv(path: &str, tab_name: &str) -> Result<AnnotatedTsv> {
    let mut rdr = csv::ReaderBuilder::new()
        .has_headers(false)
        .from_path(path)
        .with_context(|| format!("reading {path}"))?;

    let mut rows: Vec<Vec<Cell>> = Vec::new();
    let mut max_cols = 0;

    for result in rdr.records() {
        let record = result?;
        let row: Vec<Cell> = record.iter().map(|f| Cell::plain(f)).collect();
        max_cols = max_cols.max(row.len());
        rows.push(row);
    }

    // Pad rows
    for row in &mut rows {
        while row.len() < max_cols {
            row.push(Cell::plain(""));
        }
    }

    let col_indices: Vec<String> = (0..max_cols).map(col_index_to_letter).collect();
    let col_range = if max_cols > 0 {
        format!("A-{}", col_index_to_letter(max_cols - 1))
    } else {
        String::new()
    };

    Ok(AnnotatedTsv {
        meta: TsvMeta {
            sheet_name: tab_name.to_string(),
            sheet_id: 0,
            rows: rows.len(),
            cols: max_cols,
            col_range,
        },
        col_indices,
        rows,
    })
}

fn import_json(path: &str, tab_name: &str) -> Result<AnnotatedTsv> {
    let content =
        std::fs::read_to_string(path).with_context(|| format!("reading {path}"))?;
    let data: Vec<serde_json::Map<String, serde_json::Value>> =
        serde_json::from_str(&content).with_context(|| format!("parsing JSON from {path}"))?;

    if data.is_empty() {
        return Ok(AnnotatedTsv {
            meta: TsvMeta {
                sheet_name: tab_name.to_string(),
                sheet_id: 0,
                rows: 0,
                cols: 0,
                col_range: String::new(),
            },
            col_indices: vec![],
            rows: vec![],
        });
    }

    // Collect all unique keys as headers
    let mut headers = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for obj in &data {
        for key in obj.keys() {
            if seen.insert(key.clone()) {
                headers.push(key.clone());
            }
        }
    }

    let max_cols = headers.len();
    let col_indices: Vec<String> = (0..max_cols).map(col_index_to_letter).collect();

    // Header row
    let header_row: Vec<Cell> = headers.iter().map(|h| Cell::plain(h.as_str())).collect();

    // Data rows
    let mut rows = vec![header_row];
    for obj in &data {
        let row: Vec<Cell> = headers
            .iter()
            .map(|h| {
                let val = obj.get(h).map(|v| match v {
                    serde_json::Value::String(s) => s.clone(),
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::Bool(b) => if *b { "TRUE" } else { "FALSE" }.to_string(),
                    serde_json::Value::Null => String::new(),
                    other => other.to_string(),
                }).unwrap_or_default();
                Cell::plain(val)
            })
            .collect();
        rows.push(row);
    }

    let col_range = if max_cols > 0 {
        format!("A-{}", col_index_to_letter(max_cols - 1))
    } else {
        String::new()
    };

    Ok(AnnotatedTsv {
        meta: TsvMeta {
            sheet_name: tab_name.to_string(),
            sheet_id: 0,
            rows: rows.len(),
            cols: max_cols,
            col_range,
        },
        col_indices,
        rows,
    })
}
