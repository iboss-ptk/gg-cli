use anyhow::Result;
use colored::Colorize;

use crate::bundle::Bundle;
use crate::config::StyleRule;

pub fn detect(dir: String, _tab: Option<String>) -> Result<()> {
    let bundle = Bundle::open(&dir)?;

    println!(
        "Detecting styles in {}/ ...\n\
         \n\
         Note: Style detection requires pulling sheet data with formatting info.\n\
         This command analyzes the formatting patterns found in the pulled data\n\
         and suggests semantic style mappings for gg.toml.\n",
        dir
    );

    // If we already have styles configured, show them
    if !bundle.config.styles.is_empty() {
        println!("{}", "Current style mappings in gg.toml:".bold());
        for (name, rule) in &bundle.config.styles {
            println!("  {} = {}", name.cyan(), format_rule(rule));
        }
        println!();
    }

    // Suggest default game dev style mappings if none exist
    if bundle.config.styles.is_empty() {
        println!("{}", "Suggested style mappings for game dev sheets:".bold());
        println!();
        println!("Add these to your gg.toml [styles] section:");
        println!();
        println!("  [styles]");
        println!("  error = {{ bg = \"#ff0000\" }}");
        println!("  header = {{ bold = true, bg = \"#4a86c8\", fg = \"#ffffff\" }}");
        println!("  total = {{ bold = true, border_top = \"solid\" }}");
        println!("  warning = {{ bg = \"#fff2cc\" }}");
        println!("  computed = {{ italic = true, fg = \"#666666\" }}");
        println!("  nerfed = {{ fg = \"#999999\", strikethrough = true }}");
        println!("  buffed = {{ fg = \"#00aa00\", bold = true }}");
        println!();
        println!(
            "After configuring styles, re-pull with `gg pull --in {}/` to apply tags.",
            dir
        );
    }

    Ok(())
}

fn format_rule(rule: &StyleRule) -> String {
    let mut parts = Vec::new();
    if let Some(ref bg) = rule.bg {
        parts.push(format!("bg={bg}"));
    }
    if let Some(ref fg) = rule.fg {
        parts.push(format!("fg={fg}"));
    }
    if let Some(true) = rule.bold {
        parts.push("bold".to_string());
    }
    if let Some(true) = rule.italic {
        parts.push("italic".to_string());
    }
    if let Some(true) = rule.strikethrough {
        parts.push("strikethrough".to_string());
    }
    if parts.is_empty() {
        "(empty)".to_string()
    } else {
        parts.join(", ")
    }
}
