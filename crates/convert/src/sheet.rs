//! Tabelle verso Excel e CSV.
use anyhow::{Result, ensure};
use rust_xlsxwriter::{Format, Workbook};

use crate::{Flow, Kind, plain};

/// Numero scritto all'italiana o all'inglese: `1.234,56`, `1,234.56`, `(12)`, `15%`.
pub fn number(s: &str) -> Option<(f64, bool)> {
    let s = s.trim();
    let neg = s.starts_with('(') && s.ends_with(')') || s.starts_with(['-', '−']);
    let pct = s.ends_with('%');
    let t: String = s.chars().filter(|c| !matches!(c, '(' | ')' | '-' | '−' | '+' | '%' | '€' | '$' | '£' | ' ' | '\u{a0}' | '\'')).collect();
    if t.is_empty() || !t.chars().all(|c| c.is_ascii_digit() || c == '.' || c == ',') || !t.contains(|c: char| c.is_ascii_digit()) || s.chars().filter(|c| matches!(c, '-' | '−')).count() > 1 {
        return None;
    }
    // codici come 00123 restano testo
    if t.len() > 1 && t.starts_with('0') && t.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (d, c) = (t.rfind('.'), t.rfind(','));
    let groups = |sep: char| { let p: Vec<&str> = t.split(sep).collect(); p.len() > 1 && !p[0].is_empty() && p[0].len() <= 3 && p[0] != "0" && p[1..].iter().all(|g| g.len() == 3 && g.chars().all(|c| c.is_ascii_digit())) };
    let clean = match (d, c) {
        (Some(d), Some(c)) if d < c => t.replace('.', "").replace(',', "."),
        (Some(_), Some(_)) => t.replace(',', ""),
        // un solo separatore: tre cifre dopo significano migliaia
        (Some(_), None) => if groups('.') { t.replace('.', "") } else { t.clone() },
        (None, Some(_)) => if groups(',') { t.replace(',', "") } else { t.replace(',', ".") },
        _ => t.clone(),
    };
    let v: f64 = clean.parse().ok()?;
    Some((if neg { -v } else { v } / if pct { 100.0 } else { 1.0 }, pct))
}

fn tables(f: &Flow) -> Vec<(usize, &Vec<Vec<Vec<crate::Run>>>)> {
    f.pages.iter().enumerate().flat_map(|(i, p)| p.blocks.iter().filter_map(move |b| if let Kind::Table(t) = &b.kind { Some((i, t)) } else { None })).collect()
}

pub fn xlsx(f: &Flow) -> Result<Vec<u8>> {
    let list = tables(f);
    ensure!(!list.is_empty(), "nel documento non è stata trovata nessuna tabella");
    let (bold, pct) = (Format::new().set_bold(), Format::new().set_num_format("0.00%"));
    let mut wb = Workbook::new();
    for (k, (page, rows)) in list.into_iter().enumerate() {
        let ws = wb.add_worksheet();
        ws.set_name(format!("Tabella {} (p. {})", k + 1, page + 1))?;
        for (r, row) in rows.iter().enumerate() {
            for (c, cell) in row.iter().enumerate() {
                let t = plain(cell);
                let (r, c) = (r as u32, c as u16);
                match number(&t) {
                    Some((v, true)) => ws.write_number_with_format(r, c, v, &pct)?,
                    Some((v, false)) => ws.write_number(r, c, v)?,
                    None if cell.iter().any(|r| r.bold) => ws.write_string_with_format(r, c, &t, &bold)?,
                    None if t.is_empty() => continue,
                    None => ws.write_string(r, c, &t)?,
                };
            }
        }
        ws.autofit();
    }
    Ok(wb.save_to_buffer()?)
}

pub fn csv(f: &Flow) -> Result<String> {
    let list = tables(f);
    ensure!(!list.is_empty(), "nel documento non è stata trovata nessuna tabella");
    let rows: Vec<Vec<String>> = list.into_iter().flat_map(|(_, t)| t.iter().map(|r| r.iter().map(|c| plain(c)).collect()).chain([Vec::new()])).collect();
    Ok(format!("\u{feff}{}", turbopdf_core::csv::write(&rows)))
}

#[cfg(test)]
mod tests {
    use super::number;
    #[test]
    fn numbers_follow_both_conventions() {
        for (s, v) in [("1.234,56", 1234.56), ("1,234.56", 1234.56), ("1.234", 1234.0), ("12,5", 12.5), ("0.125", 0.125), ("(12)", -12.0), ("€ 1.000.000", 1e6), ("-3", -3.0)] {
            assert_eq!(number(s), Some((v, false)), "{s}");
        }
        assert_eq!(number("15%"), Some((0.15, true)));
        for s in ["", "00123", "12/03/2026", "abc", "2026-12-28", "."] {
            assert_eq!(number(s), None, "{s}");
        }
    }
}
