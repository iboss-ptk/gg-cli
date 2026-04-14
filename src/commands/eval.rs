use anyhow::Result;
use colored::Colorize;

use crate::bundle::Bundle;
use crate::eval::FormulaEngine;
use crate::tsv::parse_cell_range;

pub fn run(
    dir: String,
    tab: String,
    cells: Option<String>,
    set: Vec<String>,
    what_if: Option<String>,
    watch: Option<String>,
    write: bool,
) -> Result<()> {
    let bundle = Bundle::open(&dir)?;
    let mut tsv = bundle.load_tab(&tab)?;
    let mut engine = FormulaEngine::from_tsv(&tsv);

    // Apply --set overrides
    for assignment in &set {
        apply_override(&mut engine, assignment)?;
    }

    // Apply --what-if overrides (comma-separated)
    if let Some(ref wif) = what_if {
        for assignment in wif.split(',') {
            apply_override(&mut engine, assignment.trim())?;
        }
    }

    // Determine which cells to evaluate/display
    let target_cells = if let Some(ref range) = cells {
        parse_cell_range(range)?
    } else if let Some(ref range) = watch {
        parse_cell_range(range)?
    } else {
        // Evaluate all formula cells
        engine.evaluate_all()?;

        if write {
            engine.apply_to_tsv(&mut tsv);
            bundle.save_tab(&tab, &tsv)?;
            println!("✓ Wrote computed values back to {}", tab);
        } else {
            println!("All formulas evaluated. Use --cells or --watch to show specific results.");
        }
        return Ok(());
    };

    // Evaluate and display
    println!(
        "{}",
        format!("Evaluating {} in tab '{}':", cells.as_deref().or(watch.as_deref()).unwrap_or("all"), tab).bold()
    );

    if !set.is_empty() || what_if.is_some() {
        println!(
            "  {}",
            "With overrides applied:".dimmed()
        );
        for assignment in &set {
            println!("    {} {}", "→".cyan(), assignment);
        }
        if let Some(ref wif) = what_if {
            for part in wif.split(',') {
                println!("    {} {}", "→".cyan(), part.trim());
            }
        }
        println!();
    }

    let mut max_ref_len = 0;
    let mut results = Vec::new();

    for cell_ref in &target_cells {
        max_ref_len = max_ref_len.max(cell_ref.len());
        match engine.evaluate(cell_ref) {
            Ok(val) => results.push((cell_ref.clone(), Ok(val))),
            Err(e) => results.push((cell_ref.clone(), Err(e))),
        }
    }

    for (cell_ref, result) in &results {
        let padding = " ".repeat(max_ref_len - cell_ref.len());
        match result {
            Ok(val) => {
                let formatted = format_value(*val);
                println!("  {}{} = {}", cell_ref.cyan(), padding, formatted);
            }
            Err(e) => {
                println!(
                    "  {}{} = {}",
                    cell_ref.cyan(),
                    padding,
                    format!("ERROR: {e}").red()
                );
            }
        }
    }

    if write {
        for (cell_ref, result) in &results {
            if let Ok(val) = result {
                engine.set_value(cell_ref, *val);
            }
        }
        engine.apply_to_tsv(&mut tsv);
        bundle.save_tab(&tab, &tsv)?;
        println!("\n✓ Wrote computed values back to {}", tab);
    }

    Ok(())
}

fn apply_override(engine: &mut FormulaEngine, assignment: &str) -> Result<()> {
    let parts: Vec<&str> = assignment.splitn(2, '=').collect();
    if parts.len() != 2 {
        anyhow::bail!(
            "Invalid assignment: '{}'. Expected format: CELL=VALUE (e.g., B3=15)",
            assignment
        );
    }
    let cell_ref = parts[0].trim().to_uppercase();
    let value: f64 = parts[1]
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("Invalid number: '{}'", parts[1].trim()))?;
    engine.set_value(&cell_ref, value);
    Ok(())
}

fn format_value(n: f64) -> String {
    if n == n.floor() && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        format!("{:.4}", n)
    }
}
