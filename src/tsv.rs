use std::fmt;
use std::path::Path;

use anyhow::{Context, Result};
use regex::Regex;

/// A single cell in the annotated TSV format
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// Raw display value
    pub value: String,
    /// Optional formula (e.g., "=B3*C3")
    pub formula: Option<String>,
    /// Semantic style tags (e.g., ["header", "warning"])
    pub tags: Vec<String>,
}

impl Cell {
    pub fn plain(value: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            formula: None,
            tags: vec![],
        }
    }

    #[allow(dead_code)]
    pub fn with_formula(value: impl Into<String>, formula: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            formula: Some(formula.into()),
            tags: vec![],
        }
    }

    #[allow(dead_code)]
    pub fn with_tag(mut self, tag: impl Into<String>) -> Self {
        self.tags.push(tag.into());
        self
    }

    pub fn numeric_value(&self) -> Option<f64> {
        self.value.trim().parse::<f64>().ok()
    }
}

impl fmt::Display for Cell {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        for tag in &self.tags {
            parts.push(format!("[@{tag}]"));
        }
        if let Some(formula) = &self.formula {
            parts.push(format!("{{={formula}}}"));
        }
        parts.push(self.value.clone());
        let s = parts.join(" ");
        write!(f, "{}", s.trim())
    }
}

/// Metadata from the `##` header of an annotated TSV
#[derive(Debug, Clone)]
pub struct TsvMeta {
    pub sheet_name: String,
    pub sheet_id: u64,
    pub rows: usize,
    pub cols: usize,
    pub col_range: String,
}

/// A fully parsed annotated TSV sheet
#[derive(Debug, Clone)]
pub struct AnnotatedTsv {
    pub meta: TsvMeta,
    /// Column index letters (e.g., ["A", "B", "C", ...])
    pub col_indices: Vec<String>,
    /// Grid of rows, each row is a vec of cells
    pub rows: Vec<Vec<Cell>>,
}

impl AnnotatedTsv {
    pub fn parse(content: &str) -> Result<Self> {
        let mut lines = content.lines().peekable();
        let mut sheet_name = String::new();
        let mut sheet_id: u64 = 0;
        let mut declared_rows: usize = 0;
        let mut declared_cols: usize = 0;
        let mut col_range = String::new();

        // Parse ## metadata header
        while let Some(line) = lines.peek() {
            if let Some(rest) = line.strip_prefix("## ") {
                if let Some(val) = rest.strip_prefix("sheet: ") {
                    sheet_name = val.trim().to_string();
                } else if let Some(val) = rest.strip_prefix("sheet_id: ") {
                    sheet_id = val.trim().parse().unwrap_or(0);
                } else if let Some(val) = rest.strip_prefix("rows: ") {
                    declared_rows = val.trim().parse().unwrap_or(0);
                } else if let Some(val) = rest.strip_prefix("cols: ") {
                    let parts: Vec<&str> = val.splitn(2, ' ').collect();
                    declared_cols = parts[0].trim().parse().unwrap_or(0);
                    if parts.len() > 1 {
                        col_range = parts[1].trim_matches(|c| c == '(' || c == ')').to_string();
                    }
                }
                lines.next();
            } else if line.starts_with('#') {
                lines.next();
            } else {
                break;
            }
        }

        // Parse column index row
        let col_line = lines.next().unwrap_or("");
        let col_indices: Vec<String> = col_line.split('\t').map(|s| s.trim().to_string()).collect();

        // Parse data rows
        let tag_re = Regex::new(r"\[@(\w+)\]").unwrap();
        let formula_re = Regex::new(r"\{=([^}]+)\}").unwrap();

        let mut rows = Vec::new();
        for line in lines {
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split('\t').collect();
            let mut row = Vec::new();
            for field in fields {
                let field = field.trim();
                let tags: Vec<String> = tag_re
                    .captures_iter(field)
                    .map(|c| c[1].to_string())
                    .collect();
                let formula = formula_re.captures(field).map(|c| c[1].to_string());

                let mut value = field.to_string();
                value = tag_re.replace_all(&value, "").to_string();
                value = formula_re.replace_all(&value, "").to_string();
                let value = value.trim().to_string();

                row.push(Cell {
                    value,
                    formula,
                    tags,
                });
            }
            rows.push(row);
        }

        let actual_cols = if declared_cols > 0 {
            declared_cols
        } else {
            col_indices.len()
        };

        Ok(AnnotatedTsv {
            meta: TsvMeta {
                sheet_name,
                sheet_id,
                rows: if declared_rows > 0 {
                    declared_rows
                } else {
                    rows.len()
                },
                cols: actual_cols,
                col_range,
            },
            col_indices,
            rows,
        })
    }

    pub fn to_string_annotated(&self) -> String {
        let mut out = String::new();
        out.push_str(&format!("## sheet: {}\n", self.meta.sheet_name));
        out.push_str(&format!("## sheet_id: {}\n", self.meta.sheet_id));
        out.push_str(&format!("## rows: {}\n", self.rows.len()));
        let col_range = if self.meta.col_range.is_empty() {
            format!(
                "A-{}",
                col_index_to_letter(self.col_indices.len().saturating_sub(1))
            )
        } else {
            self.meta.col_range.clone()
        };
        out.push_str(&format!(
            "## cols: {} ({})\n",
            self.col_indices.len(),
            col_range
        ));
        out.push_str("#\n");
        out.push_str("# [@tag] = semantic style   {=FORMULA} = formula before computed value\n");
        out.push_str("#\n");

        out.push_str(&self.col_indices.join("\t"));
        out.push('\n');

        for row in &self.rows {
            let cells: Vec<String> = row.iter().map(|c| c.to_string()).collect();
            out.push_str(&cells.join("\t"));
            out.push('\n');
        }

        out
    }

    pub fn load(path: &Path) -> Result<Self> {
        let content =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        Self::parse(&content)
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_string_annotated())?;
        Ok(())
    }

    /// Get a cell by A1-style reference (e.g., "B3" → col 1, row index 1 since row 0 is headers)
    #[allow(dead_code)]
    pub fn get_cell(&self, cell_ref: &str) -> Option<&Cell> {
        let (col, row) = parse_cell_ref(cell_ref)?;
        let row_idx = row.checked_sub(2)?; // row 2 = index 0 (row 1 is header)
        self.rows.get(row_idx)?.get(col)
    }

    /// Get a mutable cell by A1-style reference
    pub fn get_cell_mut(&mut self, cell_ref: &str) -> Option<&mut Cell> {
        let (col, row) = parse_cell_ref(cell_ref)?;
        let row_idx = row.checked_sub(2)?;
        self.rows.get_mut(row_idx)?.get_mut(col)
    }
}

/// Convert A1-style cell reference to (col_index, row_number)
/// e.g., "B3" → (1, 3), "AA1" → (26, 1)
pub fn parse_cell_ref(cell_ref: &str) -> Option<(usize, usize)> {
    let cell_ref = cell_ref.trim();
    let mut col_str = String::new();
    let mut row_str = String::new();

    for ch in cell_ref.chars() {
        if ch.is_ascii_alphabetic() {
            col_str.push(ch.to_ascii_uppercase());
        } else if ch.is_ascii_digit() {
            row_str.push(ch);
        }
    }

    if col_str.is_empty() || row_str.is_empty() {
        return None;
    }

    let col = letter_to_col_index(&col_str)?;
    let row: usize = row_str.parse().ok()?;
    Some((col, row))
}

/// Parse a cell range like "D3:D52" into list of cell references
pub fn parse_cell_range(range: &str) -> Result<Vec<String>> {
    let parts: Vec<&str> = range.split(':').collect();
    if parts.len() != 2 {
        anyhow::bail!("Invalid range format: {range}. Expected format like D3:D52");
    }

    let (start_col, start_row) = parse_cell_ref(parts[0])
        .ok_or_else(|| anyhow::anyhow!("Invalid cell reference: {}", parts[0]))?;
    let (end_col, end_row) = parse_cell_ref(parts[1])
        .ok_or_else(|| anyhow::anyhow!("Invalid cell reference: {}", parts[1]))?;

    let mut refs = Vec::new();
    for col in start_col..=end_col {
        for row in start_row..=end_row {
            refs.push(format!("{}{}", col_index_to_letter(col), row));
        }
    }
    Ok(refs)
}

fn letter_to_col_index(s: &str) -> Option<usize> {
    let mut result: usize = 0;
    for ch in s.chars() {
        result = result * 26 + (ch as usize - 'A' as usize + 1);
    }
    Some(result - 1)
}

pub fn col_index_to_letter(idx: usize) -> String {
    let mut result = String::new();
    let mut n = idx + 1;
    while n > 0 {
        n -= 1;
        result.insert(0, (b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_col_conversions() {
        assert_eq!(letter_to_col_index("A"), Some(0));
        assert_eq!(letter_to_col_index("B"), Some(1));
        assert_eq!(letter_to_col_index("Z"), Some(25));
        assert_eq!(letter_to_col_index("AA"), Some(26));
        assert_eq!(col_index_to_letter(0), "A");
        assert_eq!(col_index_to_letter(25), "Z");
        assert_eq!(col_index_to_letter(26), "AA");
    }

    #[test]
    fn test_parse_cell_ref() {
        assert_eq!(parse_cell_ref("A1"), Some((0, 1)));
        assert_eq!(parse_cell_ref("B3"), Some((1, 3)));
        assert_eq!(parse_cell_ref("AA10"), Some((26, 10)));
    }

    #[test]
    fn test_parse_and_roundtrip() {
        let content = "\
## sheet: Balance
## sheet_id: 0
## rows: 3
## cols: 3 (A-C)
#
# [@tag] = semantic style   {=FORMULA} = formula before computed value
#
A\tB\tC
[@header] Level\t[@header] Base ATK\t[@header] Final
1\t10\t{=B3*C3} 10
2\t15\t{=B4*C4} 30
";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.meta.sheet_name, "Balance");
        assert_eq!(tsv.meta.sheet_id, 0);
        assert_eq!(tsv.col_indices, vec!["A", "B", "C"]);
        assert_eq!(tsv.rows.len(), 3);

        // Header row
        assert_eq!(tsv.rows[0][0].tags, vec!["header"]);
        assert_eq!(tsv.rows[0][0].value, "Level");

        // Data row with formula
        assert_eq!(tsv.rows[1][2].formula, Some("B3*C3".to_string()));
        assert_eq!(tsv.rows[1][2].value, "10");

        // Roundtrip
        let output = tsv.to_string_annotated();
        let reparsed = AnnotatedTsv::parse(&output).unwrap();
        assert_eq!(reparsed.rows.len(), tsv.rows.len());
    }
}
