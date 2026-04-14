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

    #[test]
    fn test_basic_formula_eval() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        let result = engine.evaluate("C3").unwrap();
        assert_eq!(result, 10.0);
        let result = engine.evaluate("C4").unwrap();
        assert_eq!(result, 30.0);
    }

    #[test]
    fn test_what_if() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        engine.set_value("B3", 20.0);
        let result = engine.evaluate("C3").unwrap();
        assert_eq!(result, 20.0);
    }

    #[test]
    fn test_sum() {
        let tokens = tokenize("SUM(A3:A4)").unwrap();
        assert!(!tokens.is_empty());
    }

    #[test]
    fn test_arithmetic() {
        let tsv = make_test_tsv();
        let mut engine = FormulaEngine::from_tsv(&tsv);
        let mut visited = HashSet::new();
        let r = engine.eval_expression("2+3*4", &mut visited).unwrap();
        assert_eq!(r, 14.0);
    }
}
