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

    // ── col_index / letter conversions ──────────────────────────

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
    fn test_col_triple_letter() {
        assert_eq!(letter_to_col_index("AAA"), Some(702));
        assert_eq!(col_index_to_letter(702), "AAA");
    }

    #[test]
    fn test_col_roundtrip_stress() {
        for i in 0..1000 {
            let letter = col_index_to_letter(i);
            assert_eq!(letter_to_col_index(&letter), Some(i));
        }
    }

    // ── parse_cell_ref edge cases ───────────────────────────────

    #[test]
    fn test_parse_cell_ref() {
        assert_eq!(parse_cell_ref("A1"), Some((0, 1)));
        assert_eq!(parse_cell_ref("B3"), Some((1, 3)));
        assert_eq!(parse_cell_ref("AA10"), Some((26, 10)));
    }

    #[test]
    fn test_parse_cell_ref_whitespace() {
        assert_eq!(parse_cell_ref("  B3  "), Some((1, 3)));
    }

    #[test]
    fn test_parse_cell_ref_dollar_signs() {
        // $B$3 has non-alphanumeric '$' — those are skipped, leaving B and 3
        assert_eq!(parse_cell_ref("$B$3"), Some((1, 3)));
    }

    #[test]
    fn test_parse_cell_ref_lowercase() {
        assert_eq!(parse_cell_ref("b3"), Some((1, 3)));
        assert_eq!(parse_cell_ref("aa10"), Some((26, 10)));
    }

    #[test]
    fn test_parse_cell_ref_empty() {
        assert_eq!(parse_cell_ref(""), None);
    }

    #[test]
    fn test_parse_cell_ref_only_letters() {
        assert_eq!(parse_cell_ref("ABC"), None);
    }

    #[test]
    fn test_parse_cell_ref_only_digits() {
        assert_eq!(parse_cell_ref("123"), None);
    }

    #[test]
    fn test_parse_cell_ref_special_chars() {
        assert_eq!(parse_cell_ref("!!!"), None);
    }

    // ── parse_cell_range edge cases ─────────────────────────────

    #[test]
    fn test_range_single_cell() {
        let refs = parse_cell_range("A1:A1").unwrap();
        assert_eq!(refs, vec!["A1"]);
    }

    #[test]
    fn test_range_multi_col_multi_row() {
        let refs = parse_cell_range("A1:B2").unwrap();
        assert_eq!(refs, vec!["A1", "A2", "B1", "B2"]);
    }

    #[test]
    fn test_range_inverted_returns_empty() {
        // start > end → inclusive range produces nothing
        let refs = parse_cell_range("D5:A1").unwrap();
        assert!(refs.is_empty());
    }

    #[test]
    fn test_range_no_colon() {
        assert!(parse_cell_range("A1").is_err());
    }

    #[test]
    fn test_range_too_many_colons() {
        assert!(parse_cell_range("A1:B2:C3").is_err());
    }

    #[test]
    fn test_range_invalid_ref() {
        assert!(parse_cell_range("A1:???").is_err());
    }

    // ── Cell type ───────────────────────────────────────────────

    #[test]
    fn test_cell_numeric_value_integer() {
        let c = Cell::plain("42");
        assert_eq!(c.numeric_value(), Some(42.0));
    }

    #[test]
    fn test_cell_numeric_value_float() {
        let c = Cell::plain("3.14");
        assert_eq!(c.numeric_value(), Some(3.14));
    }

    #[test]
    fn test_cell_numeric_value_negative() {
        let c = Cell::plain("-7.5");
        assert_eq!(c.numeric_value(), Some(-7.5));
    }

    #[test]
    fn test_cell_numeric_value_scientific() {
        let c = Cell::plain("1.5e3");
        assert_eq!(c.numeric_value(), Some(1500.0));
    }

    #[test]
    fn test_cell_numeric_value_non_numeric() {
        let c = Cell::plain("hello");
        assert_eq!(c.numeric_value(), None);
    }

    #[test]
    fn test_cell_numeric_value_empty() {
        let c = Cell::plain("");
        assert_eq!(c.numeric_value(), None);
    }

    #[test]
    fn test_cell_numeric_value_whitespace_padded() {
        let c = Cell::plain("  10  ");
        assert_eq!(c.numeric_value(), Some(10.0));
    }

    #[test]
    fn test_cell_display_plain() {
        let c = Cell::plain("hello");
        assert_eq!(format!("{c}"), "hello");
    }

    #[test]
    fn test_cell_display_with_formula() {
        let c = Cell::with_formula("10", "B3*C3");
        assert_eq!(format!("{c}"), "{=B3*C3} 10");
    }

    #[test]
    fn test_cell_display_with_tag() {
        let c = Cell::plain("Level").with_tag("header");
        assert_eq!(format!("{c}"), "[@header] Level");
    }

    #[test]
    fn test_cell_display_tag_and_formula() {
        let c = Cell::with_formula("5.0", "E3/D3").with_tag("warning");
        assert_eq!(format!("{c}"), "[@warning] {=E3/D3} 5.0");
    }

    #[test]
    fn test_cell_display_multiple_tags() {
        let c = Cell::plain("x").with_tag("bold").with_tag("error");
        assert_eq!(format!("{c}"), "[@bold] [@error] x");
    }

    #[test]
    fn test_cell_display_empty_value() {
        let c = Cell::plain("");
        assert_eq!(format!("{c}"), "");
    }

    // ── AnnotatedTsv parse edge cases ───────────────────────────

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
        assert_eq!(tsv.rows[0][0].tags, vec!["header"]);
        assert_eq!(tsv.rows[0][0].value, "Level");
        assert_eq!(tsv.rows[1][2].formula, Some("B3*C3".to_string()));
        assert_eq!(tsv.rows[1][2].value, "10");

        let output = tsv.to_string_annotated();
        let reparsed = AnnotatedTsv::parse(&output).unwrap();
        assert_eq!(reparsed.rows.len(), tsv.rows.len());
    }

    #[test]
    fn test_parse_empty_input() {
        let tsv = AnnotatedTsv::parse("").unwrap();
        assert_eq!(tsv.meta.sheet_name, "");
        assert_eq!(tsv.col_indices, vec![""]);
        assert_eq!(tsv.rows.len(), 0);
    }

    #[test]
    fn test_parse_only_metadata() {
        let content = "## sheet: OnlyMeta\n## sheet_id: 5\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.meta.sheet_name, "OnlyMeta");
        assert_eq!(tsv.meta.sheet_id, 5);
        assert_eq!(tsv.rows.len(), 0);
    }

    #[test]
    fn test_parse_no_metadata() {
        let content = "A\tB\n1\t2\n3\t4\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.meta.sheet_name, "");
        assert_eq!(tsv.col_indices, vec!["A", "B"]);
        assert_eq!(tsv.rows.len(), 2);
        assert_eq!(tsv.rows[0][0].value, "1");
    }

    #[test]
    fn test_parse_jagged_rows() {
        let content = "A\tB\tC\n1\t2\n3\t4\t5\t6\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.rows[0].len(), 2); // short row not padded
        assert_eq!(tsv.rows[1].len(), 4); // wider row kept as-is
    }

    #[test]
    fn test_parse_comment_rows_skipped() {
        let content = "A\tB\n# this is a comment\n1\t2\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.rows.len(), 1);
        assert_eq!(tsv.rows[0][0].value, "1");
    }

    #[test]
    fn test_parse_blank_rows_skipped() {
        let content = "A\tB\n1\t2\n\n3\t4\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.rows.len(), 2);
    }

    #[test]
    fn test_parse_multiple_tags_in_cell() {
        let content = "A\n[@bold] [@error] critical value\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.rows[0][0].tags, vec!["bold", "error"]);
        assert_eq!(tsv.rows[0][0].value, "critical value");
    }

    #[test]
    fn test_parse_formula_with_complex_expression() {
        let content = "A\n{=SUM(A1:A10)/COUNT(A1:A10)} 5.5\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(
            tsv.rows[0][0].formula,
            Some("SUM(A1:A10)/COUNT(A1:A10)".to_string())
        );
        assert_eq!(tsv.rows[0][0].value, "5.5");
    }

    #[test]
    fn test_parse_bad_sheet_id_defaults_to_zero() {
        let content = "## sheet_id: notanumber\nA\n1\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.meta.sheet_id, 0);
    }

    #[test]
    fn test_parse_unknown_metadata_ignored() {
        let content = "## sheet: X\n## unknown_key: whatever\nA\n1\n";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        assert_eq!(tsv.meta.sheet_name, "X");
        assert_eq!(tsv.rows.len(), 1);
    }

    // ── get_cell / get_cell_mut ─────────────────────────────────

    fn make_simple_tsv() -> AnnotatedTsv {
        AnnotatedTsv {
            meta: TsvMeta {
                sheet_name: "T".into(),
                sheet_id: 0,
                rows: 2,
                cols: 2,
                col_range: "A-B".into(),
            },
            col_indices: vec!["A".into(), "B".into()],
            rows: vec![
                vec![Cell::plain("h1"), Cell::plain("h2")],
                vec![Cell::plain("10"), Cell::plain("20")],
            ],
        }
    }

    #[test]
    fn test_get_cell_valid() {
        let tsv = make_simple_tsv();
        let cell = tsv.get_cell("A2").unwrap();
        assert_eq!(cell.value, "h1");
        let cell = tsv.get_cell("B3").unwrap();
        assert_eq!(cell.value, "20");
    }

    #[test]
    fn test_get_cell_row_1_returns_none() {
        // Row 1 maps to row_idx = 1-2 which underflows via checked_sub
        let tsv = make_simple_tsv();
        assert!(tsv.get_cell("A1").is_none());
    }

    #[test]
    fn test_get_cell_row_0_returns_none() {
        let tsv = make_simple_tsv();
        assert!(tsv.get_cell("A0").is_none());
    }

    #[test]
    fn test_get_cell_out_of_bounds_row() {
        let tsv = make_simple_tsv();
        assert!(tsv.get_cell("A99").is_none());
    }

    #[test]
    fn test_get_cell_out_of_bounds_col() {
        let tsv = make_simple_tsv();
        assert!(tsv.get_cell("Z2").is_none());
    }

    #[test]
    fn test_get_cell_mut_updates_value() {
        let mut tsv = make_simple_tsv();
        let cell = tsv.get_cell_mut("B3").unwrap();
        cell.value = "99".to_string();
        assert_eq!(tsv.rows[1][1].value, "99");
    }

    // ── to_string_annotated / roundtrip stress ──────────────────

    #[test]
    fn test_roundtrip_preserves_formulas_and_tags() {
        let content = "\
## sheet: RT
## sheet_id: 42
#
A\tB
[@header] Name\t[@header] Score
Alice\t{=SUM(B3:B5)} 100
[@warning] Bob\t{=B3*2} 200
";
        let tsv = AnnotatedTsv::parse(content).unwrap();
        let output = tsv.to_string_annotated();
        let reparsed = AnnotatedTsv::parse(&output).unwrap();

        assert_eq!(reparsed.meta.sheet_name, "RT");
        assert_eq!(reparsed.meta.sheet_id, 42);
        assert_eq!(reparsed.rows.len(), tsv.rows.len());

        for (i, (orig, re)) in tsv.rows.iter().zip(reparsed.rows.iter()).enumerate() {
            for (j, (oc, rc)) in orig.iter().zip(re.iter()).enumerate() {
                assert_eq!(oc.value, rc.value, "value mismatch at row {i} col {j}");
                assert_eq!(oc.formula, rc.formula, "formula mismatch at row {i} col {j}");
                assert_eq!(oc.tags, rc.tags, "tags mismatch at row {i} col {j}");
            }
        }
    }

    #[test]
    fn test_roundtrip_empty_sheet() {
        let tsv = AnnotatedTsv {
            meta: TsvMeta {
                sheet_name: "Empty".into(),
                sheet_id: 0,
                rows: 0,
                cols: 0,
                col_range: "".into(),
            },
            col_indices: vec![],
            rows: vec![],
        };
        let output = tsv.to_string_annotated();
        let reparsed = AnnotatedTsv::parse(&output).unwrap();
        assert_eq!(reparsed.meta.sheet_name, "Empty");
        assert_eq!(reparsed.rows.len(), 0);
    }
}
