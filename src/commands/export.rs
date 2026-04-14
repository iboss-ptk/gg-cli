use anyhow::Result;

use crate::bundle::Bundle;

pub fn run(dir: String, tab: String, format: String, out: String) -> Result<()> {
    let bundle = Bundle::open(&dir)?;
    let tsv = bundle.load_tab(&tab)?;

    match format.as_str() {
        "csv" => export_csv(&tsv, &out)?,
        "json" => export_json(&tsv, &out)?,
        _ => anyhow::bail!("Unsupported format: {}. Use 'csv' or 'json'.", format),
    }

    println!("✓ Exported '{}' to {} ({})", tab, out, format);
    Ok(())
}

fn export_csv(tsv: &crate::tsv::AnnotatedTsv, out: &str) -> Result<()> {
    let mut wtr = csv::Writer::from_path(out)?;

    for row in &tsv.rows {
        let fields: Vec<&str> = row.iter().map(|c| c.value.as_str()).collect();
        wtr.write_record(&fields)?;
    }

    wtr.flush()?;
    Ok(())
}

fn export_json(tsv: &crate::tsv::AnnotatedTsv, out: &str) -> Result<()> {
    if tsv.rows.is_empty() {
        std::fs::write(out, "[]")?;
        return Ok(());
    }

    // Use first row as headers
    let headers: Vec<String> = tsv.rows[0].iter().map(|c| c.value.clone()).collect();

    let mut records = Vec::new();
    for row in tsv.rows.iter().skip(1) {
        let mut obj = serde_json::Map::new();
        for (i, cell) in row.iter().enumerate() {
            let key = headers.get(i).cloned().unwrap_or_else(|| format!("col_{}", i));
            let value = if let Some(n) = cell.numeric_value() {
                serde_json::Value::Number(
                    serde_json::Number::from_f64(n).unwrap_or_else(|| serde_json::Number::from(0)),
                )
            } else {
                serde_json::Value::String(cell.value.clone())
            };
            obj.insert(key, value);
        }
        records.push(serde_json::Value::Object(obj));
    }

    let json = serde_json::to_string_pretty(&records)?;
    std::fs::write(out, json)?;
    Ok(())
}
