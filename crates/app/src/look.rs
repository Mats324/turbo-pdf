//! Aspetto dettato da rustyfiles quando turboPDF gira come suo componente: tema, colori, carattere, materiale e lingua di `look.json`.
use std::path::PathBuf;
use std::time::SystemTime;

use gpui_kit::{Hsla, Rgba, SharedString};
use turbopdf_core::settings::Material;

pub struct Look {
    pub dark: bool,
    pub material: Material,
    pub italian: bool,
    pub font: Option<SharedString>,
    pub text_percent: f32,
    pub accent: Option<Hsla>,
    pub accent_text: Option<Hsla>,
    pub text: Option<Hsla>,
    pub muted: Option<Hsla>,
    pub border: Option<Hsla>,
    pub card: Option<Hsla>,
    pub danger: Option<Hsla>,
    /// Colore della finestra, con la trasparenza da stendere sul materiale.
    pub window: Option<Hsla>,
    /// Sfocatura, tinta, rifrazione, saturazione.
    pub glass: Option<[f32; 4]>,
}

/// Il file, se rustyfiles ci ha avviati o se stiamo nella sua cartella dei componenti.
pub fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RUSTYFILES_LOOK") {
        return Some(p.into());
    }
    let exe = std::env::current_exe().ok()?;
    // <componenti>\turbopdf\<versione>\turboPDF.exe
    Some(exe.parent()?.parent()?.parent()?.join("look.json")).filter(|p| p.is_file())
}
pub fn stamp() -> Option<SystemTime> {
    std::fs::metadata(path()?).ok()?.modified().ok()
}
pub fn load() -> Option<Look> {
    parse(&std::fs::read_to_string(path()?).ok()?)
}

fn color(v: &serde_json::Value) -> Option<Hsla> {
    let h = v.as_str()?.strip_prefix('#').filter(|h| h.is_ascii())?;
    let n = u32::from_str_radix(h, 16).ok()?;
    let n = match h.len() { 6 => n << 8 | 0xff, 8 => n, _ => return None };
    let b = |s: u32| (n >> s & 0xff) as f32 / 255.0;
    Some(Rgba { r: b(24), g: b(16), b: b(8), a: b(0) }.into())
}

/// Si legge ciò che si conosce; un campo mancante o sbagliato lascia l'aspetto di turboPDF.
fn parse(s: &str) -> Option<Look> {
    let v: serde_json::Value = serde_json::from_str(s).ok()?;
    if v["version"].as_u64()? != 1 { return None }
    let c = &v["colors"];
    let theme = v["theme"].as_str().unwrap_or("light");
    let g = &v["glass"];
    let part = |k: &str| g[k].as_f64().map(|n| n as f32);
    Some(Look {
        dark: theme != "light",
        material: match v["material"].as_str() { _ if theme == "black" => Material::Solid, Some("glass") => Material::Glass, Some("solid") => Material::Solid, _ => Material::Mica },
        italian: v["language"].as_str().is_some_and(|l| l.starts_with("it")),
        font: v["font"].as_str().filter(|f| !f.trim().is_empty()).map(|f| f.to_string().into()),
        text_percent: v["text_percent"].as_f64().unwrap_or(100.0).clamp(70.0, 200.0) as f32,
        accent: color(&v["accent"]), accent_text: color(&c["accent_text"]), text: color(&c["text"]), muted: color(&c["text_secondary"]), border: color(&c["border"]), card: color(&c["card"]), danger: color(&c["danger"]), window: color(&c["window"]),
        glass: (|| Some([part("frost")?, part("tint")?, part("refraction")?, part("saturation")?]))(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_the_documented_file_and_survives_a_strange_one() {
        let l = parse(r##"{"version":1,"theme":"dark","language":"it","accent":"#29F7FF","font":"Segoe UI","text_percent":112,"material":"glass","glass":{"frost":50,"tint":40,"refraction":30,"saturation":20,"surface":50},"colors":{"window":"#20202066","text":"#FFFFFFF0"}}"##).unwrap();
        assert!(l.dark && l.italian && l.material == Material::Glass);
        assert_eq!((l.text_percent, l.glass), (112.0, Some([50.0, 40.0, 30.0, 20.0])));
        assert!((l.window.unwrap().a - 0.4).abs() < 0.01 && l.card.is_none());
        assert!(parse(r##"{"version":1,"accent":"#zz","colors":5}"##).unwrap().accent.is_none());
        assert!(parse(r#"{"version":2}"#).is_none() && parse("no").is_none());
    }
}
