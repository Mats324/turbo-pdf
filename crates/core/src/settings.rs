//! Preferenze e documenti recenti, in un solo file JSON.
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Material {
    Mica,
    Glass,
    #[default]
    Solid,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Recent {
    pub path: PathBuf,
    pub page: u32,
    pub zoom: f32,
}

/// Disposizione della finestra scelta dall'utente.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layout {
    pub left: bool,
    pub right: bool,
    pub bottom: bool,
    pub left_width: f32,
    pub right_width: f32,
    pub bottom_height: f32,
    /// Altezza dei pannelli ai lati. Zero: quanto serve a ciò che contengono.
    pub left_height: f32,
    pub right_height: f32,
    /// Quale pannello sta dove.
    pub dock: crate::dock::Dock,
    /// Nomi sempre visibili. Altrimenti compaiono al passaggio del puntatore.
    pub labels: bool,
    /// Barre cambiate dall'utente: area, poi comandi in ordine. `|` separa i gruppi.
    pub bars: BTreeMap<String, Vec<String>>,
    /// Aree mostrate, in ordine. Vuoto: tutte, nell'ordine di partenza.
    pub areas: Vec<String>,
}

/// Come usare i colori delle aree.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Palette {
    /// Un colore per area.
    #[default]
    Areas,
    /// Solo blu e arancio, distinguibili con ogni forma comune di daltonismo.
    Safe,
    /// Un colore solo.
    Plain,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Density {
    Compact,
    #[default]
    Normal,
    /// Bersagli da almeno 44 pixel, per il tocco e per chi ha poca precisione.
    Large,
}

impl Default for Layout {
    fn default() -> Self {
        Self { left: true, right: true, bottom: false, left_width: 184.0, right_width: 280.0, bottom_height: 240.0, left_height: 0.0, right_height: 0.0, dock: Default::default(), labels: false, bars: BTreeMap::new(), areas: Vec::new() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    pub material: Material,
    pub english: bool,
    /// Nome che accompagna i commenti dentro il PDF. Vuoto finché l'utente non lo scrive: chi riceve il file lo leggerebbe.
    pub author: String,
    /// Il nome è una scelta. Le prime versioni ci mettevano da sole quello di Windows.
    #[serde(default)]
    pub chosen: bool,
    /// Non lascia sul disco l'elenco dei documenti aperti.
    pub private: bool,
    pub recent: Vec<Recent>,
    /// L'assistente resta spento finché non lo si accende.
    pub ai_enabled: bool,
    pub ai_model: String,
    pub ocr_language: String,
    pub layout: Layout,
    /// Grandezza dei testi dell'interfaccia, in percento.
    pub text_size: u32,
    /// La scelta dell'aspetto è già stata mostrata.
    pub welcomed: bool,
    /// Bianco e nero pieni e bordi visibili. Si accende da solo con il contrasto elevato di Windows.
    pub contrast: bool,
    pub palette: Palette,
    /// Colore delle azioni principali, da un elenco controllato.
    pub accent: usize,
    pub density: Density,
    /// Niente animazioni, anche se Windows le permette.
    pub still: bool,
    /// Scorciatoie cambiate: comando e tasti. Vuoto: nessuna.
    pub keys: BTreeMap<String, String>,
    /// All'avvio riapre finestre e schede dell'ultima volta. Le modifiche non salvate tornano sempre.
    pub resume: bool,
    pub tabs: Tabs,
    /// Documenti preferiti.
    pub favourites: Vec<PathBuf>,
    /// Ambienti di lavoro.
    pub spaces: Vec<Space>,
}

/// Come si comportano le schede.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tabs {
    /// Un documento nuovo si apre accanto a quello in uso, non in fondo.
    pub beside: bool,
    /// Ogni documento nella sua finestra.
    pub windows: bool,
    /// Un documento aperto dai recenti lascia il posto al successivo.
    pub preview: bool,
    /// Non liberare mai la memoria delle schede che non si guardano.
    pub keep: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Space {
    pub name: String,
    /// Senza schede: vale solo la disposizione della prima.
    pub wins: Vec<crate::session::Win>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            material: Material::Solid,
            english: false,
            author: String::new(),
            chosen: true,
            private: false,
            recent: Vec::new(),
            ai_enabled: false,
            ai_model: "claude-opus-5-6".into(),
            ocr_language: String::new(),
            layout: Layout::default(),
            text_size: 100,
            welcomed: false,
            contrast: false,
            palette: Palette::Areas,
            accent: 0,
            density: Density::Normal,
            still: false,
            keys: BTreeMap::new(),
            resume: true,
            tabs: Tabs::default(),
            favourites: Vec::new(),
            spaces: Vec::new(),
        }
    }
}

const PROFILE: [&str; 12] = ["theme", "material", "layout", "text_size", "contrast", "palette", "accent", "density", "still", "keys", "resume", "tabs"];

impl Settings {
    pub fn dir() -> PathBuf {
        std::env::var_os("TURBOPDF_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join("turboPDF"))
    }
    /// Un file illeggibile non deve impedire l'avvio: si mette da parte e si torna alla copia precedente.
    pub fn load() -> Self {
        Self::load_from(&Self::dir())
    }
    fn load_from(dir: &Path) -> Self {
        let mut s = Self::read_from(dir);
        if !std::mem::replace(&mut s.chosen, true) && std::env::var("USERNAME").is_ok_and(|n| n == s.author) { s.author.clear() }
        s
    }
    fn read_from(dir: &Path) -> Self {
        let (file, old) = (dir.join("settings.json"), dir.join("settings.prima.json"));
        let read = |p: &Path| std::fs::read(p).ok().map(|b| serde_json::from_slice::<Self>(&b));
        match read(&file) {
            Some(Ok(s)) => return s,
            Some(Err(_)) => { let _ = std::fs::rename(&file, dir.join("settings.illeggibile.json")); }
            None => {}
        }
        read(&old).and_then(Result::ok).unwrap_or_default()
    }
    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Self::dir())
    }
    fn save_to(&self, dir: &Path) -> anyhow::Result<()> {
        std::fs::create_dir_all(dir)?;
        let file = dir.join("settings.json");
        let now = serde_json::to_vec_pretty(self)?;
        let before = std::fs::read(&file).ok();
        if before.as_ref() == Some(&now) { return Ok(()) }
        // la copia precedente non deve conservare ciò che si è chiesto di dimenticare
        if self.private { crate::store::write(&dir.join("settings.prima.json"), &now)? }
        else if let Some(b) = before.filter(|b| serde_json::from_slice::<Self>(b).is_ok()) { crate::store::write(&dir.join("settings.prima.json"), &b)? }
        crate::store::write(&file, &now)
    }
    /// Tutto ciò che riguarda aspetto e disposizione, per portarlo altrove: mai file recenti, nome o assistente.
    pub fn profile(&self) -> serde_json::Value {
        let all = serde_json::to_value(self).unwrap_or_default();
        serde_json::Value::Object(PROFILE.iter().filter_map(|k| Some((k.to_string(), all.get(*k)?.clone()))).collect())
    }
    /// Applica un profilo. Le voci sconosciute si ignorano; una sbagliata lo rifiuta tutto.
    pub fn adopt(&mut self, profile: &serde_json::Value) -> anyhow::Result<()> {
        let mut all = serde_json::to_value(&*self)?;
        let p = profile.as_object().ok_or_else(|| anyhow::anyhow!("non è un profilo di turboPDF"))?;
        anyhow::ensure!(PROFILE.iter().any(|k| p.contains_key(*k)), "non è un profilo di turboPDF");
        for k in PROFILE { if let Some(v) = p.get(k) { all[k] = v.clone() } }
        *self = serde_json::from_value(all)?;
        Ok(())
    }
    pub fn remember(&mut self, path: &Path, page: u32, zoom: f32) {
        if self.private { return self.recent.clear() }
        self.recent.retain(|r| r.path != path);
        self.recent.insert(0, Recent { path: path.into(), page, zoom });
        self.recent.truncate(20);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn old_files_keep_their_choices_and_get_the_new_defaults() {
        let s: Settings = serde_json::from_str(r#"{"theme":"dark","material":"mica","layout":{"left":false}}"#).unwrap();
        assert_eq!((s.theme, s.material, s.welcomed, s.text_size), (Theme::Dark, Material::Mica, false, 100));
        assert_eq!(s.layout, Layout { left: false, ..Layout::default() });
    }
    #[test]
    fn a_broken_file_gives_back_the_previous_choices() {
        let d = std::env::temp_dir().join(format!("turbopdf-settings-{}", std::process::id()));
        let mut s = Settings { text_size: 130, ..Settings::default() };
        s.save_to(&d).unwrap();
        s.text_size = 160;
        s.save_to(&d).unwrap();
        assert_eq!(Settings::load_from(&d).text_size, 160);
        std::fs::write(d.join("settings.json"), [0u8; 300]).unwrap();
        assert_eq!(Settings::load_from(&d).text_size, 130);
        assert!(d.join("settings.illeggibile.json").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }
    #[test]
    fn a_profile_moves_the_look_and_nothing_personal() {
        let mut a = Settings { theme: Theme::Dark, text_size: 150, author: "Ann".into(), ..Settings::default() };
        a.keys.insert("Save".into(), "ctrl-alt-s".into());
        a.remember(Path::new("C:/segreto.pdf"), 1, 0.0);
        a.spaces.push(Space { name: "segreto".into(), wins: Vec::new() });
        a.favourites.push("C:/segreto.pdf".into());
        let p = a.profile();
        assert!(!p.to_string().contains("segreto") && !p.to_string().contains("Ann"));
        let mut b = Settings { author: "Bob".into(), ..Settings::default() };
        b.adopt(&p).unwrap();
        assert_eq!((b.theme, b.text_size, b.author.as_str(), b.keys["Save"].as_str()), (Theme::Dark, 150, "Bob", "ctrl-alt-s"));
        let before = b.text_size;
        assert!(b.adopt(&serde_json::json!({"text_size": "grande"})).is_err() && b.text_size == before);
        assert!(b.adopt(&serde_json::json!({"altro": 1})).is_err());
    }
}
