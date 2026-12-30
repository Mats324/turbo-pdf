//! Intervalli di pagine scritti da una persona: `1-3,8,-2` (le ultime due).
use anyhow::{Context, Result, ensure};

/// Indici da zero, nell'ordine scritto. `None` o `tutte`: ogni pagina.
pub fn pages(s: Option<&str>, count: usize) -> Result<Vec<usize>> {
    let s = s.unwrap_or("").trim();
    if s.is_empty() || s == "tutte" {
        return Ok((0..count).collect());
    }
    let mut out = Vec::new();
    for part in s.split([',', ';', ' ']).filter(|p| !p.is_empty()) {
        let num = |t: &str| -> Result<usize> {
            let n: usize = t.parse().ok().with_context(|| format!("«{part}» non è un intervallo di pagine"))?;
            ensure!((1..=count).contains(&n), "la pagina {n} non esiste: il documento ne ha {count}");
            Ok(n - 1)
        };
        match part {
            "pari" => out.extend((1..count).step_by(2)),
            "dispari" => out.extend((0..count).step_by(2)),
            _ => match part.split_once('-') {
                Some(("", b)) => out.extend(count - num(b)? - 1..count),
                Some((a, "")) => out.extend(num(a)?..count),
                Some((a, b)) => {
                    let (a, b) = (num(a)?, num(b)?);
                    if a <= b { out.extend(a..=b) } else { out.extend((b..=a).rev()) }
                }
                None => out.push(num(part)?),
            },
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::pages;
    #[test]
    fn ranges_read_as_people_write_them() {
        assert_eq!(pages(Some("1-3, 8"), 10).unwrap(), [0, 1, 2, 7]);
        assert_eq!(pages(Some("-2"), 10).unwrap(), [8, 9]);
        assert_eq!(pages(Some("9-"), 10).unwrap(), [8, 9]);
        assert_eq!(pages(Some("3-1"), 10).unwrap(), [2, 1, 0]);
        assert_eq!(pages(Some("pari"), 5).unwrap(), [1, 3]);
        assert_eq!(pages(None, 2).unwrap(), [0, 1]);
        assert!(pages(Some("11"), 10).is_err());
        assert!(pages(Some("0"), 10).is_err());
        assert!(pages(Some("x"), 10).is_err());
    }
}
