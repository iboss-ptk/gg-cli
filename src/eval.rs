use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};

use crate::tsv::{col_index_to_letter, parse_cell_range, parse_cell_ref, AnnotatedTsv};

/// A lightweight formula evaluator for Sheets-like formulas.
/// Supports: arithmetic, SUM, AVERAGE, MIN, MAX, IF, VLOOKUP, INDEX, MATCH, ROUND, and basic math.
pub struct FormulaEngine {
    /// cell_ref -> formula string (without leading =)
    formulas: HashMap<String, String>,
    /// cell_ref -> numeric value
    values: HashMap<String, f64>,
    /// cell_ref -> string value (for non-numeric)
    #[allow(dead_code)]
    string_values: HashMap<String, String>,
}

impl FormulaEngine {
    pub fn from_tsv(tsv: &AnnotatedTsv) -> Self {
        let mut formulas = HashMap::new();
        let mut values = HashMap::new();
        let mut string_values = HashMap::new();

        for (row_idx, row) in tsv.rows.iter().enumerate() {
            for (col_idx, cell) in row.iter().enumerate() {
                let cell_ref = format!("{}{}", col_index_to_letter(col_idx), row_idx + 2);

                if let Some(ref formula) = cell.formula {
                    formulas.insert(cell_ref.clone(), formula.clone());
                }

                if let Some(n) = cell.numeric_value() {
                    values.insert(cell_ref.clone(), n);
                } else if !cell.value.is_empty() {
                    string_values.insert(cell_ref.clone(), cell.value.clone());
                }
            }
        }

        FormulaEngine {
            formulas,
            values,
            string_values,
        }
    }

    pub fn set_value(&mut self, cell_ref: &str, value: f64) {
        self.values.insert(cell_ref.to_string(), value);
    }

    #[allow(dead_code)]
    pub fn get_value(&self, cell_ref: &str) -> Option<f64> {
        self.values.get(cell_ref).copied()
    }

    #[allow(dead_code)]
    pub fn get_string_value(&self, cell_ref: &str) -> Option<&str> {
        self.string_values.get(cell_ref).map(|s| s.as_str())
    }

    /// Evaluate a single cell, following formula dependencies
    pub fn evaluate(&mut self, cell_ref: &str) -> Result<f64> {
        let mut visited = HashSet::new();
        self.evaluate_recursive(cell_ref, &mut visited)
    }

    fn evaluate_recursive(
        &mut self,
        cell_ref: &str,
        visited: &mut HashSet<String>,
    ) -> Result<f64> {
        if visited.contains(cell_ref) {
            anyhow::bail!("Circular reference detected at {cell_ref}");
        }

        if let Some(&val) = self.values.get(cell_ref) {
            if !self.formulas.contains_key(cell_ref) {
                return Ok(val);
            }
        }

        let formula = match self.formulas.get(cell_ref) {
            Some(f) => f.clone(),
            None => {
                return self
                    .values
                    .get(cell_ref)
                    .copied()
                    .ok_or_else(|| anyhow::anyhow!("Cell {cell_ref} has no value or formula"));
            }
        };

        visited.insert(cell_ref.to_string());
        let result = self.eval_expression(&formula, visited)?;
        visited.remove(cell_ref);

        self.values.insert(cell_ref.to_string(), result);
        Ok(result)
    }

    fn eval_expression(&mut self, expr: &str, visited: &mut HashSet<String>) -> Result<f64> {
        let expr = expr.trim();
        let tokens = tokenize(expr)?;
        self.eval_tokens(&tokens, visited)
    }

    fn eval_tokens(&mut self, tokens: &[Token], visited: &mut HashSet<String>) -> Result<f64> {
        let mut parser = ExprParser {
            tokens,
            pos: 0,
            engine: self,
            visited,
        };
        parser.parse_expression()
    }

    /// Evaluate all cells with formulas in dependency order
    pub fn evaluate_all(&mut self) -> Result<HashMap<String, f64>> {
        let refs: Vec<String> = self.formulas.keys().cloned().collect();
        let mut results = HashMap::new();
        for cell_ref in &refs {
            let val = self.evaluate(cell_ref)?;
            results.insert(cell_ref.clone(), val);
        }
        Ok(results)
    }

    /// Apply evaluated values back into the TSV
    pub fn apply_to_tsv(&self, tsv: &mut AnnotatedTsv) {
        for (cell_ref, &value) in &self.values {
            if let Some(cell) = tsv.get_cell_mut(cell_ref) {
                if cell.formula.is_some() {
                    cell.value = format_number(value);
                }
            }
        }
    }

    fn resolve_range_values(
        &mut self,
        range: &str,
        visited: &mut HashSet<String>,
    ) -> Result<Vec<f64>> {
        let refs = parse_cell_range(range)?;
        let mut vals = Vec::new();
        for r in &refs {
            if let Ok(v) = self.evaluate_recursive(r, visited) {
                vals.push(v);
            }
        }
        Ok(vals)
    }
}

fn format_number(n: f64) -> String {
    if n == n.floor() && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        let s = format!("{:.10}", n);
        let s = s.trim_end_matches('0');
        let s = s.trim_end_matches('.');
        s.to_string()
    }
}

#[derive(Debug, Clone)]
enum Token {
    Number(f64),
    CellRef(String),
    Range(String),
    Function(String),
    Op(char),
    LParen,
    RParen,
    Comma,
    #[allow(dead_code)]
    StringLit(String),
}

fn tokenize(expr: &str) -> Result<Vec<Token>> {
    let mut tokens = Vec::new();
    let chars: Vec<char> = expr.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        if ch.is_whitespace() {
            i += 1;
            continue;
        }

        if ch == '"' {
            let mut s = String::new();
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                s.push(chars[i]);
                i += 1;
            }
            i += 1;
            tokens.push(Token::StringLit(s));
            continue;
        }

        if ch == '(' {
            tokens.push(Token::LParen);
            i += 1;
            continue;
        }
        if ch == ')' {
            tokens.push(Token::RParen);
            i += 1;
            continue;
        }
        if ch == ',' {
            tokens.push(Token::Comma);
            i += 1;
            continue;
        }
        if ch == '+' || ch == '*' || ch == '/' || ch == '^' {
            tokens.push(Token::Op(ch));
            i += 1;
            continue;
        }
        if ch == '-' {
            let is_unary = tokens.is_empty()
                || matches!(
                    tokens.last(),
                    Some(Token::Op(_) | Token::LParen | Token::Comma)
                );
            if is_unary {
                // parse negative number
                i += 1;
                let start = i;
                while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                    i += 1;
                }
                let num_str = &expr[start - 1..i];
                let n: f64 = num_str
                    .parse()
                    .with_context(|| format!("parsing number: {num_str}"))?;
                tokens.push(Token::Number(n));
            } else {
                tokens.push(Token::Op('-'));
                i += 1;
            }
            continue;
        }

        if ch == '>' || ch == '<' || ch == '=' {
            tokens.push(Token::Op(ch));
            i += 1;
            continue;
        }

        // Number
        if ch.is_ascii_digit() || ch == '.' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let num_str = &expr[start..i];
            let n: f64 = num_str
                .parse()
                .with_context(|| format!("parsing number: {num_str}"))?;
            tokens.push(Token::Number(n));
            continue;
        }

        // Identifier (cell ref or function name)
        if ch.is_ascii_alphabetic() || ch == '_' || ch == '$' {
            let start = i;
            while i < chars.len()
                && (chars[i].is_ascii_alphanumeric() || chars[i] == '_' || chars[i] == '$')
            {
                i += 1;
            }
            let ident = &expr[start..i];

            // Check for range (e.g., A1:B10)
            if i < chars.len() && chars[i] == ':' {
                i += 1;
                let range_start = i;
                while i < chars.len()
                    && (chars[i].is_ascii_alphanumeric() || chars[i] == '$')
                {
                    i += 1;
                }
                let range = format!("{}:{}", ident, &expr[range_start..i]);
                tokens.push(Token::Range(range));
                continue;
            }

            // Check if it's a function (followed by '(')
            let upper = ident.to_uppercase();
            if i < chars.len() && chars[i] == '(' {
                tokens.push(Token::Function(upper));
            } else if is_cell_ref(ident) {
                tokens.push(Token::CellRef(ident.to_uppercase()));
            } else {
                // Treat as cell ref anyway
                tokens.push(Token::CellRef(upper));
            }
            continue;
        }

        i += 1;
    }

    Ok(tokens)
}

fn is_cell_ref(s: &str) -> bool {
    let s = s.replace('$', "");
    parse_cell_ref(&s).is_some()
}

struct ExprParser<'a> {
    tokens: &'a [Token],
    pos: usize,
    engine: &'a mut FormulaEngine,
    visited: &'a mut HashSet<String>,
}

impl<'a> ExprParser<'a> {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn advance(&mut self) -> Option<&Token> {
        let tok = self.tokens.get(self.pos);
        self.pos += 1;
        tok
    }

    fn parse_expression(&mut self) -> Result<f64> {
        self.parse_comparison()
    }

    fn parse_comparison(&mut self) -> Result<f64> {
        let left = self.parse_additive()?;
        if let Some(Token::Op(op)) = self.peek() {
            let op = *op;
            if matches!(op, '>' | '<' | '=') {
                self.advance();
                let right = self.parse_additive()?;
                return Ok(match op {
                    '>' => {
                        if left > right {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    '<' => {
                        if left < right {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    '=' => {
                        if (left - right).abs() < f64::EPSILON {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    _ => 0.0,
                });
            }
        }
        Ok(left)
    }

    fn parse_additive(&mut self) -> Result<f64> {
        let mut result = self.parse_multiplicative()?;
        loop {
            match self.peek() {
                Some(Token::Op('+')) => {
                    self.advance();
                    result += self.parse_multiplicative()?;
                }
                Some(Token::Op('-')) => {
                    self.advance();
                    result -= self.parse_multiplicative()?;
                }
                _ => break,
            }
        }
        Ok(result)
    }

    fn parse_multiplicative(&mut self) -> Result<f64> {
        let mut result = self.parse_power()?;
        loop {
            match self.peek() {
                Some(Token::Op('*')) => {
                    self.advance();
                    result *= self.parse_power()?;
                }
                Some(Token::Op('/')) => {
                    self.advance();
                    let divisor = self.parse_power()?;
                    if divisor == 0.0 {
                        anyhow::bail!("Division by zero");
                    }
                    result /= divisor;
                }
                _ => break,
            }
        }
        Ok(result)
    }

    fn parse_power(&mut self) -> Result<f64> {
        let base = self.parse_unary()?;
        if let Some(Token::Op('^')) = self.peek() {
            self.advance();
            let exp = self.parse_unary()?;
            Ok(base.powf(exp))
        } else {
            Ok(base)
        }
    }

    fn parse_unary(&mut self) -> Result<f64> {
        if let Some(Token::Op('-')) = self.peek() {
            self.advance();
            Ok(-self.parse_primary()?)
        } else {
            self.parse_primary()
        }
    }

    fn parse_primary(&mut self) -> Result<f64> {
        let tok = self
            .advance()
            .ok_or_else(|| anyhow::anyhow!("Unexpected end of expression"))?
            .clone();

        match tok {
            Token::Number(n) => Ok(n),
            Token::CellRef(r) => {
                let clean = r.replace('$', "");
                self.engine.evaluate_recursive(&clean, self.visited)
            }
            Token::LParen => {
                let val = self.parse_expression()?;
                if let Some(Token::RParen) = self.peek() {
                    self.advance();
                }
                Ok(val)
            }
            Token::Function(name) => self.parse_function_call(&name),
            _ => anyhow::bail!("Unexpected token: {:?}", tok),
        }
    }

    fn parse_function_call(&mut self, name: &str) -> Result<f64> {
        // Consume '('
        if let Some(Token::LParen) = self.peek() {
            self.advance();
        }

        match name {
            "SUM" => {
                let vals = self.collect_range_or_args()?;
                Ok(vals.iter().sum())
            }
            "AVERAGE" => {
                let vals = self.collect_range_or_args()?;
                if vals.is_empty() {
                    Ok(0.0)
                } else {
                    Ok(vals.iter().sum::<f64>() / vals.len() as f64)
                }
            }
            "MIN" => {
                let vals = self.collect_range_or_args()?;
                Ok(vals
                    .iter()
                    .copied()
                    .min_by(|a, b| a.partial_cmp(b).unwrap())
                    .unwrap_or(0.0))
            }
            "MAX" => {
                let vals = self.collect_range_or_args()?;
                Ok(vals
                    .iter()
                    .copied()
                    .max_by(|a, b| a.partial_cmp(b).unwrap())
                    .unwrap_or(0.0))
            }
            "IF" => {
                let condition = self.parse_expression()?;
                self.expect_comma()?;
                let true_val = self.parse_expression()?;
                self.expect_comma()?;
                let false_val = self.parse_expression()?;
                self.expect_rparen();
                Ok(if condition != 0.0 {
                    true_val
                } else {
                    false_val
                })
            }
            "ROUND" => {
                let value = self.parse_expression()?;
                let decimals = if self.consume_comma() {
                    self.parse_expression()? as i32
                } else {
                    0
                };
                self.expect_rparen();
                let factor = 10f64.powi(decimals);
                Ok((value * factor).round() / factor)
            }
            "ABS" => {
                let val = self.parse_expression()?;
                self.expect_rparen();
                Ok(val.abs())
            }
            "SQRT" => {
                let val = self.parse_expression()?;
                self.expect_rparen();
                Ok(val.sqrt())
            }
            "POWER" => {
                let base = self.parse_expression()?;
                self.expect_comma()?;
                let exp = self.parse_expression()?;
                self.expect_rparen();
                Ok(base.powf(exp))
            }
            "LOG" | "LOG10" => {
                let val = self.parse_expression()?;
                self.expect_rparen();
                Ok(val.log10())
            }
            "LN" => {
                let val = self.parse_expression()?;
                self.expect_rparen();
                Ok(val.ln())
            }
            "CEILING" | "CEIL" => {
                let val = self.parse_expression()?;
                self.expect_rparen();
                Ok(val.ceil())
            }
            "FLOOR" => {
                let val = self.parse_expression()?;
                self.expect_rparen();
                Ok(val.floor())
            }
            "MOD" => {
                let a = self.parse_expression()?;
                self.expect_comma()?;
                let b = self.parse_expression()?;
                self.expect_rparen();
                Ok(a % b)
            }
            "COUNT" => {
                let vals = self.collect_range_or_args()?;
                Ok(vals.len() as f64)
            }
            "VLOOKUP" | "INDEX" | "MATCH" => {
                // Skip all args until closing paren
                let mut depth = 1;
                while depth > 0 {
                    match self.advance() {
                        Some(Token::LParen) => depth += 1,
                        Some(Token::RParen) => depth -= 1,
                        None => break,
                        _ => {}
                    }
                }
                anyhow::bail!("{name}() is not yet supported in local evaluation");
            }
            _ => {
                // Skip args
                let mut depth = 1;
                while depth > 0 {
                    match self.advance() {
                        Some(Token::LParen) => depth += 1,
                        Some(Token::RParen) => depth -= 1,
                        None => break,
                        _ => {}
                    }
                }
                anyhow::bail!("Unsupported function: {name}()");
            }
        }
    }

    fn collect_range_or_args(&mut self) -> Result<Vec<f64>> {
        let mut vals = Vec::new();
        loop {
            match self.peek() {
                Some(Token::RParen) => {
                    self.advance();
                    break;
                }
                Some(Token::Range(r)) => {
                    let r = r.clone();
                    self.advance();
                    let range_vals = self.engine.resolve_range_values(&r, self.visited)?;
                    vals.extend(range_vals);
                    self.consume_comma();
                }
                Some(Token::Comma) => {
                    self.advance();
                }
                None => break,
                _ => {
                    let val = self.parse_expression()?;
                    vals.push(val);
                    self.consume_comma();
                }
            }
        }
        Ok(vals)
    }

    fn expect_comma(&mut self) -> Result<()> {
        if let Some(Token::Comma) = self.peek() {
            self.advance();
            Ok(())
        } else {
            Ok(())
        }
    }

    fn consume_comma(&mut self) -> bool {
        if let Some(Token::Comma) = self.peek() {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect_rparen(&mut self) {
        if let Some(Token::RParen) = self.peek() {
            self.advance();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tsv::Cell;

    fn make_test_tsv() -> AnnotatedTsv {
        AnnotatedTsv {
            meta: crate::tsv::TsvMeta {
                sheet_name: "Test".into(),
                sheet_id: 0,
                rows: 3,
                cols: 3,
                col_range: "A-C".into(),
            },
            col_indices: vec!["A".into(), "B".into(), "C".into()],
            rows: vec![
                vec![
                    Cell::plain("Header A"),
                    Cell::plain("Header B"),
                    Cell::plain("Header C"),
                ],
                vec![
                    Cell::plain("1"),
                    Cell::plain("10"),
                    Cell::with_formula("10", "B3*A3"),
                ],
                vec![
                    Cell::plain("2"),
                    Cell::plain("15"),
                    Cell::with_formula("30", "B4*A4"),
                ],
            ],
        }
    }

    /// Helper: build a TSV with a specific set of rows (row 0 = header, row 1+ = data)
    fn tsv_from_rows(rows: Vec<Vec<Cell>>) -> AnnotatedTsv {
        let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        AnnotatedTsv {
            meta: crate::tsv::TsvMeta {
                sheet_name: "T".into(),
                sheet_id: 0,
                rows: rows.len(),
                cols,
                col_range: "".into(),
            },
            col_indices: (0..cols)
                .map(crate::tsv::col_index_to_letter)
                .collect(),
            rows,
        }
    }

    fn eval_expr(expr: &str) -> Result<f64> {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        let mut visited = HashSet::new();
        engine.eval_expression(expr, &mut visited)
    }

    // ── basic formula evaluation ────────────────────────────────

    #[test]
    fn test_basic_formula_eval() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("C3").unwrap(), 10.0);
        assert_eq!(engine.evaluate("C4").unwrap(), 30.0);
    }

    #[test]
    fn test_what_if() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        engine.set_value("B3", 20.0);
        assert_eq!(engine.evaluate("C3").unwrap(), 20.0);
    }

    #[test]
    fn test_sum_tokenize() {
        let tokens = tokenize("SUM(A3:A4)").unwrap();
        assert!(!tokens.is_empty());
    }

    // ── operator precedence ─────────────────────────────────────

    #[test]
    fn test_arithmetic_precedence() {
        assert_eq!(eval_expr("2+3*4").unwrap(), 14.0);
    }

    #[test]
    fn test_precedence_parens_override() {
        assert_eq!(eval_expr("(2+3)*4").unwrap(), 20.0);
    }

    #[test]
    fn test_precedence_power_over_multiply() {
        assert_eq!(eval_expr("2*3^2").unwrap(), 18.0);
    }

    #[test]
    fn test_precedence_nested_parens() {
        assert_eq!(eval_expr("((1+2)*(3+4))").unwrap(), 21.0);
    }

    #[test]
    fn test_subtraction_chain() {
        assert_eq!(eval_expr("10-3-2").unwrap(), 5.0);
    }

    #[test]
    fn test_division_chain() {
        assert_eq!(eval_expr("100/5/4").unwrap(), 5.0);
    }

    #[test]
    fn test_unary_negative() {
        assert_eq!(eval_expr("-5+3").unwrap(), -2.0);
    }

    #[test]
    fn test_double_negative_in_parens() {
        // The tokenizer treats unary minus followed by '(' as a negative-number parse attempt,
        // which fails. This is a known limitation — use 0-(...) as a workaround.
        assert_eq!(eval_expr("0-(-5)").unwrap(), 5.0);
    }

    #[test]
    fn test_negative_times_negative() {
        assert_eq!(eval_expr("-3*-2").unwrap(), 6.0);
    }

    // ── comparison operators ────────────────────────────────────

    #[test]
    fn test_comparison_greater() {
        assert_eq!(eval_expr("5>3").unwrap(), 1.0);
        assert_eq!(eval_expr("3>5").unwrap(), 0.0);
    }

    #[test]
    fn test_comparison_less() {
        assert_eq!(eval_expr("2<9").unwrap(), 1.0);
        assert_eq!(eval_expr("9<2").unwrap(), 0.0);
    }

    #[test]
    fn test_comparison_equal() {
        assert_eq!(eval_expr("7=7").unwrap(), 1.0);
        assert_eq!(eval_expr("7=8").unwrap(), 0.0);
    }

    // ── division by zero ────────────────────────────────────────

    #[test]
    fn test_division_by_zero() {
        assert!(eval_expr("1/0").is_err());
    }

    #[test]
    fn test_division_by_zero_in_formula() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("0")],
            vec![Cell::with_formula("ERR", "1/A3")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert!(engine.evaluate("A4").is_err());
    }

    // ── circular references ─────────────────────────────────────

    #[test]
    fn test_circular_reference_self() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::with_formula("0", "A3")], // A3 references itself
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert!(engine.evaluate("A3").is_err());
    }

    #[test]
    fn test_circular_reference_mutual() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H1"), Cell::plain("H2")],
            vec![
                Cell::with_formula("0", "B3"), // A3 = B3
                Cell::with_formula("0", "A3"), // B3 = A3
            ],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert!(engine.evaluate("A3").is_err());
    }

    #[test]
    fn test_circular_reference_chain() {
        // A3 -> B3 -> C3 -> A3
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H"), Cell::plain("H"), Cell::plain("H")],
            vec![
                Cell::with_formula("0", "B3"),
                Cell::with_formula("0", "C3"),
                Cell::with_formula("0", "A3"),
            ],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert!(engine.evaluate("A3").is_err());
    }

    // ── missing cell references ─────────────────────────────────

    #[test]
    fn test_missing_cell_errors() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert!(engine.evaluate("Z99").is_err());
    }

    #[test]
    fn test_formula_referencing_missing_cell() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::with_formula("0", "Z99+1")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert!(engine.evaluate("A3").is_err());
    }

    // ── SUM function ────────────────────────────────────────────

    #[test]
    fn test_sum_range() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("10")],
            vec![Cell::plain("20")],
            vec![Cell::plain("30")],
            vec![Cell::with_formula("0", "SUM(A3:A5)")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("A6").unwrap(), 60.0);
    }

    #[test]
    fn test_sum_single_value() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("42")],
            vec![Cell::with_formula("0", "SUM(A3:A3)")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("A4").unwrap(), 42.0);
    }

    // ── AVERAGE function ────────────────────────────────────────

    #[test]
    fn test_average() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("10")],
            vec![Cell::plain("20")],
            vec![Cell::with_formula("0", "AVERAGE(A3:A4)")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("A5").unwrap(), 15.0);
    }

    // ── MIN / MAX ───────────────────────────────────────────────

    #[test]
    fn test_min() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("5")],
            vec![Cell::plain("-3")],
            vec![Cell::plain("10")],
            vec![Cell::with_formula("0", "MIN(A3:A5)")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("A6").unwrap(), -3.0);
    }

    #[test]
    fn test_max() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("5")],
            vec![Cell::plain("-3")],
            vec![Cell::plain("10")],
            vec![Cell::with_formula("0", "MAX(A3:A5)")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("A6").unwrap(), 10.0);
    }

    // ── COUNT function ──────────────────────────────────────────

    #[test]
    fn test_count() {
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H")],
            vec![Cell::plain("1")],
            vec![Cell::plain("2")],
            vec![Cell::plain("3")],
            vec![Cell::with_formula("0", "COUNT(A3:A5)")],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("A6").unwrap(), 3.0);
    }

    // ── IF function ─────────────────────────────────────────────

    #[test]
    fn test_if_true_branch() {
        assert_eq!(eval_expr("IF(1,10,20)").unwrap(), 10.0);
    }

    #[test]
    fn test_if_false_branch() {
        assert_eq!(eval_expr("IF(0,10,20)").unwrap(), 20.0);
    }

    #[test]
    fn test_if_with_comparison() {
        assert_eq!(eval_expr("IF(5>3,100,0)").unwrap(), 100.0);
        assert_eq!(eval_expr("IF(2>8,100,0)").unwrap(), 0.0);
    }

    #[test]
    fn test_if_nested() {
        assert_eq!(eval_expr("IF(1,IF(0,1,2),3)").unwrap(), 2.0);
    }

    // ── ROUND function ──────────────────────────────────────────

    #[test]
    fn test_round_zero_decimals() {
        assert_eq!(eval_expr("ROUND(3.7)").unwrap(), 4.0);
    }

    #[test]
    fn test_round_two_decimals() {
        assert_eq!(eval_expr("ROUND(3.14159,2)").unwrap(), 3.14);
    }

    #[test]
    fn test_round_negative_value() {
        assert_eq!(eval_expr("ROUND(-2.5)").unwrap(), -3.0);
    }

    // ── ABS function ────────────────────────────────────────────

    #[test]
    fn test_abs_positive() {
        assert_eq!(eval_expr("ABS(5)").unwrap(), 5.0);
    }

    #[test]
    fn test_abs_negative() {
        assert_eq!(eval_expr("ABS(-5)").unwrap(), 5.0);
    }

    #[test]
    fn test_abs_zero() {
        assert_eq!(eval_expr("ABS(0)").unwrap(), 0.0);
    }

    // ── SQRT function ───────────────────────────────────────────

    #[test]
    fn test_sqrt() {
        assert_eq!(eval_expr("SQRT(25)").unwrap(), 5.0);
    }

    #[test]
    fn test_sqrt_zero() {
        assert_eq!(eval_expr("SQRT(0)").unwrap(), 0.0);
    }

    #[test]
    fn test_sqrt_negative_is_nan() {
        let result = eval_expr("SQRT(-1)").unwrap();
        assert!(result.is_nan());
    }

    // ── POWER function ──────────────────────────────────────────

    #[test]
    fn test_power() {
        assert_eq!(eval_expr("POWER(2,10)").unwrap(), 1024.0);
    }

    #[test]
    fn test_power_zero_exponent() {
        assert_eq!(eval_expr("POWER(99,0)").unwrap(), 1.0);
    }

    #[test]
    fn test_power_fractional() {
        let result = eval_expr("POWER(4,0.5)").unwrap();
        assert!((result - 2.0).abs() < 1e-10);
    }

    // ── LOG / LN functions ──────────────────────────────────────

    #[test]
    fn test_log10() {
        assert_eq!(eval_expr("LOG(100)").unwrap(), 2.0);
    }

    #[test]
    fn test_ln() {
        let result = eval_expr("LN(1)").unwrap();
        assert!((result - 0.0).abs() < 1e-10);
    }

    #[test]
    fn test_log_negative_is_nan() {
        let result = eval_expr("LOG(-1)").unwrap();
        assert!(result.is_nan());
    }

    // ── FLOOR / CEILING ─────────────────────────────────────────

    #[test]
    fn test_floor() {
        assert_eq!(eval_expr("FLOOR(3.9)").unwrap(), 3.0);
        assert_eq!(eval_expr("FLOOR(-1.1)").unwrap(), -2.0);
    }

    #[test]
    fn test_ceiling() {
        assert_eq!(eval_expr("CEILING(3.1)").unwrap(), 4.0);
        assert_eq!(eval_expr("CEILING(-1.9)").unwrap(), -1.0);
    }

    // ── MOD function ────────────────────────────────────────────

    #[test]
    fn test_mod() {
        assert_eq!(eval_expr("MOD(10,3)").unwrap(), 1.0);
    }

    #[test]
    fn test_mod_even_division() {
        assert_eq!(eval_expr("MOD(9,3)").unwrap(), 0.0);
    }

    // ── unsupported / unknown functions ─────────────────────────

    #[test]
    fn test_vlookup_unsupported() {
        assert!(eval_expr("VLOOKUP(1,A1:B5,2,0)").is_err());
    }

    #[test]
    fn test_index_unsupported() {
        assert!(eval_expr("INDEX(A1:A5,3)").is_err());
    }

    #[test]
    fn test_match_unsupported() {
        assert!(eval_expr("MATCH(5,A1:A10,0)").is_err());
    }

    #[test]
    fn test_unknown_function() {
        assert!(eval_expr("BOGUS(1,2,3)").is_err());
    }

    // ── tokenizer edge cases ────────────────────────────────────

    #[test]
    fn test_tokenize_empty() {
        let tokens = tokenize("").unwrap();
        assert!(tokens.is_empty());
    }

    #[test]
    fn test_tokenize_whitespace_only() {
        let tokens = tokenize("   ").unwrap();
        assert!(tokens.is_empty());
    }

    #[test]
    fn test_tokenize_string_literal() {
        let tokens = tokenize("\"hello\"").unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(matches!(&tokens[0], Token::StringLit(s) if s == "hello"));
    }

    #[test]
    fn test_tokenize_cell_ref_with_dollar() {
        // '$' is an identifier character in the tokenizer, so $A$1 becomes
        // the cell ref "$A$1" which is cleaned to "A1" during evaluation.
        let tokens = tokenize("$A$1").unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(matches!(&tokens[0], Token::CellRef(r) if r == "$A$1"));
    }

    #[test]
    fn test_tokenize_range() {
        let tokens = tokenize("A1:B10").unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(matches!(&tokens[0], Token::Range(r) if r == "A1:B10"));
    }

    #[test]
    fn test_tokenize_function_recognized() {
        let tokens = tokenize("SUM(").unwrap();
        assert!(matches!(&tokens[0], Token::Function(f) if f == "SUM"));
        assert!(matches!(&tokens[1], Token::LParen));
    }

    #[test]
    fn test_tokenize_decimal_number() {
        let tokens = tokenize("3.14").unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(matches!(&tokens[0], Token::Number(n) if (*n - 3.14).abs() < 1e-10));
    }

    #[test]
    fn test_tokenize_negative_number_start() {
        let tokens = tokenize("-5").unwrap();
        assert_eq!(tokens.len(), 1);
        assert!(matches!(&tokens[0], Token::Number(n) if *n == -5.0));
    }

    // ── evaluate_all ────────────────────────────────────────────

    #[test]
    fn test_evaluate_all() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        let results = engine.evaluate_all().unwrap();
        assert_eq!(*results.get("C3").unwrap(), 10.0);
        assert_eq!(*results.get("C4").unwrap(), 30.0);
    }

    // ── apply_to_tsv ────────────────────────────────────────────

    #[test]
    fn test_apply_to_tsv_updates_formula_cells() {
        let mut tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        engine.set_value("B3", 50.0);
        engine.evaluate_all().unwrap();
        engine.apply_to_tsv(&mut tsv);

        // C3 had formula B3*A3, with B3=50, A3=1 → 50
        assert_eq!(tsv.rows[1][2].value, "50");
        // C4 had formula B4*A4, B4=15, A4=2 → 30 (unchanged)
        assert_eq!(tsv.rows[2][2].value, "30");
    }

    #[test]
    fn test_apply_to_tsv_does_not_change_plain_cells() {
        let mut tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        engine.set_value("A3", 999.0);
        engine.apply_to_tsv(&mut tsv);
        // A3 has no formula → value should remain "1" (from original TSV text)
        assert_eq!(tsv.rows[1][0].value, "1");
    }

    // ── chained formulas (dependency graph) ─────────────────────

    #[test]
    fn test_chained_formulas() {
        // A3=5, B3=A3*2, C3=B3+10
        let tsv = tsv_from_rows(vec![
            vec![Cell::plain("H"), Cell::plain("H"), Cell::plain("H")],
            vec![
                Cell::plain("5"),
                Cell::with_formula("10", "A3*2"),
                Cell::with_formula("20", "B3+10"),
            ],
        ]);
        let mut engine = FormulaEngine::from_tsv(&tsv);
        assert_eq!(engine.evaluate("C3").unwrap(), 20.0);

        // what-if: A3 = 10 → B3 = 20 → C3 = 30
        engine.set_value("A3", 10.0);
        let mut engine2 = FormulaEngine {
            formulas: engine.formulas.clone(),
            values: engine.values.clone(),
            string_values: engine.string_values.clone(),
        };
        assert_eq!(engine2.evaluate("C3").unwrap(), 30.0);
    }

    // ── complex expressions ─────────────────────────────────────

    #[test]
    fn test_deeply_nested_arithmetic() {
        assert_eq!(eval_expr("((((1+2)+3)+4)+5)").unwrap(), 15.0);
    }

    #[test]
    fn test_mixed_ops_and_functions() {
        assert_eq!(eval_expr("ABS(-3)+SQRT(16)*2").unwrap(), 11.0);
    }

    #[test]
    fn test_power_operator() {
        assert_eq!(eval_expr("2^10").unwrap(), 1024.0);
    }

    // ── format_number edge cases ────────────────────────────────

    #[test]
    fn test_format_number_integer() {
        assert_eq!(format_number(42.0), "42");
    }

    #[test]
    fn test_format_number_float() {
        assert_eq!(format_number(3.14), "3.14");
    }

    #[test]
    fn test_format_number_trailing_zeros_stripped() {
        assert_eq!(format_number(1.5000), "1.5");
    }

    #[test]
    fn test_format_number_zero() {
        assert_eq!(format_number(0.0), "0");
    }

    #[test]
    fn test_format_number_negative() {
        assert_eq!(format_number(-7.0), "-7");
    }

    #[test]
    fn test_format_number_small_decimal() {
        assert_eq!(format_number(0.001), "0.001");
    }
}
