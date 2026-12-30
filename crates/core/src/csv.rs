//! CSV con `;` o `,`: il separatore si riconosce dalla prima riga.
pub fn parse(s: &str) -> Vec<Vec<String>> {
    let s = s.trim_start_matches('\u{feff}');
    let first = s.lines().next().unwrap_or("");
    let sep = if first.matches(';').count() >= first.matches(',').count() && first.contains(';') { ';' } else { ',' };
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), String::new(), false);
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '"' if quoted && it.peek() == Some(&'"') => {
                cell.push('"');
                it.next();
            }
            '"' => quoted = !quoted,
            c if c == sep && !quoted => row.push(std::mem::take(&mut cell)),
            '\r' if !quoted => {}
            '\n' if !quoted => {
                row.push(std::mem::take(&mut cell));
                rows.push(std::mem::take(&mut row));
            }
            c => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        row.push(cell);
        rows.push(row);
    }
    rows
}
pub fn write(rows: &[Vec<String>]) -> String {
    rows.iter().map(|r| r.iter().map(|c| if c.contains([';', '"', '\n', '\r']) { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() }).collect::<Vec<_>>().join(";") + "\r\n").collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quotes_and_new_lines_survive() {
        let r = vec![vec!["a;b".to_string(), "c\"d".into()], vec!["riga\ndue".into(), String::new()]];
        assert_eq!(parse(&write(&r)), r);
        assert_eq!(parse("a,b\n1,2"), [["a", "b"], ["1", "2"]]);
    }
}
