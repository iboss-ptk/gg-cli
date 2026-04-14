use anyhow::{Context, Result};
use google_sheets4::api::{
    BatchUpdateValuesRequest, CellData, Color, GridData, RowData, Sheet, Spreadsheet, TextFormat,
    ValueRange,
};
use google_sheets4::Sheets;

use crate::config::StyleRule;
use crate::tsv::{col_index_to_letter, AnnotatedTsv, Cell, TsvMeta};

pub type SheetsHub =
    Sheets<hyper_rustls::HttpsConnector<hyper::client::HttpConnector>>;

pub async fn create_hub() -> Result<SheetsHub> {
    let auth = crate::auth::build_authenticator().await?;

    let connector = hyper_rustls::HttpsConnectorBuilder::new()
        .with_native_roots()?
        .https_or_http()
        .enable_http1()
        .build();

    let client = hyper::Client::builder().build(connector);
    Ok(Sheets::new(client, auth))
}

/// Fetch full spreadsheet data including values and formatting
pub async fn fetch_spreadsheet(hub: &SheetsHub, spreadsheet_id: &str) -> Result<Spreadsheet> {
    let (_, spreadsheet) = hub
        .spreadsheets()
        .get(spreadsheet_id)
        .include_grid_data(true)
        .doit()
        .await
        .context("fetching spreadsheet")?;
    Ok(spreadsheet)
}

/// Convert a Google Sheets Sheet object into our annotated TSV format
pub fn sheet_to_annotated_tsv(
    sheet: &Sheet,
    style_map: &std::collections::BTreeMap<String, StyleRule>,
) -> AnnotatedTsv {
    let props = sheet.properties.as_ref();
    let title = props
        .and_then(|p| p.title.as_deref())
        .unwrap_or("Untitled");
    let sheet_id = props.and_then(|p| p.sheet_id).unwrap_or(0) as u64;

    let grid_data: &[GridData] = sheet.data.as_deref().unwrap_or(&[]);

    let mut all_rows: Vec<Vec<Cell>> = Vec::new();
    let mut max_cols: usize = 0;

    for grid in grid_data {
        let row_data: &[RowData] = grid.row_data.as_deref().unwrap_or(&[]);
        for row in row_data {
            let cells: &[CellData] = row.values.as_deref().unwrap_or(&[]);
            let mut tsv_row = Vec::new();
            for cell_data in cells {
                let value = extract_cell_value(cell_data);
                let formula = cell_data
                    .user_entered_value
                    .as_ref()
                    .and_then(|v| v.formula_value.as_ref())
                    .map(|f| f.trim_start_matches('=').to_string());
                let tags = detect_style_tags(cell_data, style_map);
                tsv_row.push(Cell {
                    value,
                    formula,
                    tags,
                });
            }
            max_cols = max_cols.max(tsv_row.len());
            all_rows.push(tsv_row);
        }
    }

    for row in &mut all_rows {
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

    AnnotatedTsv {
        meta: TsvMeta {
            sheet_name: title.to_string(),
            sheet_id,
            rows: all_rows.len(),
            cols: max_cols,
            col_range,
        },
        col_indices,
        rows: all_rows,
    }
}

fn extract_cell_value(cell: &CellData) -> String {
    if let Some(ev) = &cell.effective_value {
        if let Some(s) = &ev.string_value {
            return s.clone();
        }
        if let Some(n) = ev.number_value {
            if n == n.floor() && n.abs() < 1e15 {
                return format!("{}", n as i64);
            }
            return format!("{}", n);
        }
        if let Some(b) = ev.bool_value {
            return if b {
                "TRUE".to_string()
            } else {
                "FALSE".to_string()
            };
        }
    }
    if let Some(fv) = &cell.formatted_value {
        return fv.clone();
    }
    String::new()
}

fn detect_style_tags(
    cell: &CellData,
    style_map: &std::collections::BTreeMap<String, StyleRule>,
) -> Vec<String> {
    let format = match &cell.effective_format {
        Some(f) => f,
        None => return vec![],
    };

    let mut matched_tags = Vec::new();

    for (tag_name, rule) in style_map {
        let mut matches = true;
        let mut has_criteria = false;

        if let Some(ref bg_hex) = rule.bg {
            has_criteria = true;
            if let Some(ref bg_color) = format.background_color {
                if !color_matches_hex(bg_color, bg_hex) {
                    matches = false;
                }
            } else {
                matches = false;
            }
        }

        if let Some(ref fg_hex) = rule.fg {
            has_criteria = true;
            if let Some(ref tf) = format.text_format {
                if let Some(ref fg_color) = tf.foreground_color {
                    if !color_matches_hex(fg_color, fg_hex) {
                        matches = false;
                    }
                } else {
                    matches = false;
                }
            } else {
                matches = false;
            }
        }

        if let Some(bold) = rule.bold {
            has_criteria = true;
            let is_bold = format
                .text_format
                .as_ref()
                .and_then(|tf| tf.bold)
                .unwrap_or(false);
            if bold != is_bold {
                matches = false;
            }
        }

        if let Some(italic) = rule.italic {
            has_criteria = true;
            let is_italic = format
                .text_format
                .as_ref()
                .and_then(|tf| tf.italic)
                .unwrap_or(false);
            if italic != is_italic {
                matches = false;
            }
        }

        if let Some(strikethrough) = rule.strikethrough {
            has_criteria = true;
            let is_strike = format
                .text_format
                .as_ref()
                .and_then(|tf| tf.strikethrough)
                .unwrap_or(false);
            if strikethrough != is_strike {
                matches = false;
            }
        }

        if has_criteria && matches {
            matched_tags.push(tag_name.clone());
        }
    }

    matched_tags
}

fn color_matches_hex(color: &Color, hex: &str) -> bool {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return false;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).unwrap_or(0);
    let g = u8::from_str_radix(&hex[2..4], 16).unwrap_or(0);
    let b = u8::from_str_radix(&hex[4..6], 16).unwrap_or(0);

    let cr = (color.red.unwrap_or(0.0) * 255.0) as u8;
    let cg = (color.green.unwrap_or(0.0) * 255.0) as u8;
    let cb = (color.blue.unwrap_or(0.0) * 255.0) as u8;

    (cr as i16 - r as i16).unsigned_abs() <= 2
        && (cg as i16 - g as i16).unsigned_abs() <= 2
        && (cb as i16 - b as i16).unsigned_abs() <= 2
}

/// Build ValueRange objects for pushing changes to the API
pub fn build_value_ranges(sheet_name: &str, changes: &[(String, String)]) -> Vec<ValueRange> {
    changes
        .iter()
        .map(|(cell_ref, value)| ValueRange {
            range: Some(format!("'{}'!{}", sheet_name, cell_ref)),
            major_dimension: Some("ROWS".to_string()),
            values: Some(vec![vec![serde_json::Value::String(value.clone())]]),
        })
        .collect()
}

/// Push changes to Google Sheets using batch update
pub async fn push_changes(
    hub: &SheetsHub,
    spreadsheet_id: &str,
    value_ranges: Vec<ValueRange>,
) -> Result<()> {
    let req = BatchUpdateValuesRequest {
        data: Some(value_ranges),
        value_input_option: Some("USER_ENTERED".to_string()),
        ..Default::default()
    };

    hub.spreadsheets()
        .values_batch_update(req, spreadsheet_id)
        .doit()
        .await
        .context("pushing changes to Google Sheets")?;

    Ok(())
}

/// Collect unique formatting patterns from a sheet for style detection
#[allow(dead_code)]
pub fn collect_format_patterns(sheet: &Sheet) -> Vec<(FormatPattern, usize)> {
    let mut patterns: std::collections::HashMap<FormatPattern, usize> =
        std::collections::HashMap::new();

    let grid_data = sheet.data.as_deref().unwrap_or(&[]);
    for grid in grid_data {
        let rows = grid.row_data.as_deref().unwrap_or(&[]);
        for row in rows {
            let cells = row.values.as_deref().unwrap_or(&[]);
            for cell in cells {
                if let Some(fmt) = &cell.effective_format {
                    let pattern = FormatPattern {
                        bg: fmt.background_color.as_ref().map(color_to_hex),
                        fg: fmt
                            .text_format
                            .as_ref()
                            .and_then(|tf| tf.foreground_color.as_ref())
                            .map(color_to_hex),
                        bold: fmt
                            .text_format
                            .as_ref()
                            .and_then(|tf| tf.bold)
                            .unwrap_or(false),
                        italic: fmt
                            .text_format
                            .as_ref()
                            .and_then(|tf| tf.italic)
                            .unwrap_or(false),
                        strikethrough: fmt
                            .text_format
                            .as_ref()
                            .and_then(|tf| tf.strikethrough)
                            .unwrap_or(false),
                    };
                    *patterns.entry(pattern).or_insert(0) += 1;
                }
            }
        }
    }

    let mut sorted: Vec<_> = patterns.into_iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    sorted
}

#[derive(Debug, Clone, Hash, PartialEq, Eq)]
#[allow(dead_code)]
pub struct FormatPattern {
    pub bg: Option<String>,
    pub fg: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub strikethrough: bool,
}

#[allow(dead_code)]
impl FormatPattern {
    pub fn to_style_rule(&self) -> StyleRule {
        StyleRule {
            bg: self.bg.clone(),
            fg: self.fg.clone(),
            bold: if self.bold { Some(true) } else { None },
            italic: if self.italic { Some(true) } else { None },
            strikethrough: if self.strikethrough { Some(true) } else { None },
            border_top: None,
            border_bottom: None,
        }
    }

    pub fn suggest_name(&self) -> String {
        let mut hints = Vec::new();
        if self.bold {
            hints.push("bold");
        }
        if self.italic {
            hints.push("italic");
        }
        if self.strikethrough {
            hints.push("strikethrough");
        }
        if let Some(ref bg) = self.bg {
            let lower = bg.to_lowercase();
            if lower.contains("ff0000") || lower.contains("ff4444") {
                hints.push("error");
            } else if lower.contains("fff2cc") || lower.contains("ffff00") {
                hints.push("warning");
            } else if lower.contains("00ff00") || lower.contains("d9ead3") {
                hints.push("success");
            }
        }
        if hints.is_empty() {
            "custom".to_string()
        } else {
            hints.join("_")
        }
    }
}

#[allow(dead_code)]
fn color_to_hex(color: &Color) -> String {
    let r = (color.red.unwrap_or(0.0) * 255.0) as u8;
    let g = (color.green.unwrap_or(0.0) * 255.0) as u8;
    let b = (color.blue.unwrap_or(0.0) * 255.0) as u8;
    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

#[allow(dead_code)]
pub fn extract_text_format_info(
    tf: &TextFormat,
) -> (Option<bool>, Option<bool>, Option<bool>) {
    (tf.bold, tf.italic, tf.strikethrough)
}
