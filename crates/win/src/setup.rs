//! Installazione per il solo utente corrente: file, menu Start, «Apri con», menu del tasto destro. Tutto si annulla.
use std::path::{Path, PathBuf};

use anyhow::{Context as _, Result, ensure};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::{IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellLink};
use windows::core::{HSTRING, Interface as _};
use windows_registry::{CURRENT_USER, Key};

/// File che compongono il programma. Le licenze stanno accanto, come chiedono.
pub const FILES: &[&str] = &["turboPDF.exe", "turbopdf-worker.exe", "turbopdf-cli.exe", "pdfium.dll", "LICENZE.txt", "LEGGIMI.txt"];
const IMPORTABLE: &[&str] = &[".docx", ".doc", ".odt", ".rtf", ".xlsx", ".xls", ".ods", ".pptx", ".ppt", ".odp", ".jpg", ".jpeg", ".png", ".tif", ".tiff", ".bmp", ".md", ".html", ".txt"];
const ID: &str = "turboPDF.Document";
const UNINSTALL: &str = r"Microsoft\Windows\CurrentVersion\Uninstall\turboPDF";

/// Voci del tasto destro su un PDF: argomento e nome nelle due lingue.
const VERBS: &[(&str, &str, &str)] = &[("comprimi", "Comprimi…", "Compress…"), ("esporta", "Esporta in Word, Excel, immagini…", "Export to Word, Excel, images…"), ("ocr", "Riconosci il testo (OCR)…", "Recognise text (OCR)…"), ("proteggi", "Proteggi con password…", "Protect with password…"), ("dividi", "Dividi…", "Split…")];

/// Dove scrivere: il vero registro, oppure un ramo e una cartella di prova.
pub struct Place {
    pub software: String,
    pub programs: PathBuf,
    pub start_menu: PathBuf,
    pub send_to: PathBuf,
}
impl Place {
    pub fn user() -> Result<Self> {
        // prove complete senza toccare il profilo: tutto finisce in una cartella e in un ramo del registro a parte
        if let Some(d) = std::env::var_os("TURBOPDF_INSTALLA_IN").map(PathBuf::from) {
            return Ok(Self { software: r"Software\turboPDF-prova".into(), programs: d.join("Programmi"), start_menu: d.join("Start"), send_to: d.join("Invia") });
        }
        let var = |n: &str| std::env::var_os(n).map(PathBuf::from).with_context(|| format!("manca la variabile {n}"));
        let roaming = var("APPDATA")?.join(r"Microsoft\Windows");
        Ok(Self { software: "Software".into(), programs: var("LOCALAPPDATA")?.join(r"Programs\turboPDF"), start_menu: roaming.join(r"Start Menu\Programs"), send_to: roaming.join("SendTo") })
    }
    fn key(&self, path: &str) -> Result<Key> {
        Ok(CURRENT_USER.create(format!(r"{}\{path}", self.software))?)
    }
    fn drop_tree(&self, path: &str) {
        let _ = CURRENT_USER.remove_tree(format!(r"{}\{path}", self.software));
    }
    fn drop_value(&self, path: &str, name: &str) {
        if let Ok(k) = CURRENT_USER.options().read().write().open(format!(r"{}\{path}", self.software)) { let _ = k.remove_value(name); }
    }
    fn links(&self) -> [PathBuf; 3] {
        [self.start_menu.join("turboPDF.lnk"), self.send_to.join("Unisci con turboPDF.lnk"), self.send_to.join("Merge with turboPDF.lnk")]
    }
}

/// «Apri con», elenco delle app predefinite e tasto destro. La scelta dell'app predefinita resta all'utente: Windows non la concede ai programmi.
pub fn register(at: &Place, exe: &Path, english: bool) -> Result<()> {
    let exe_s = exe.to_str().context("percorso non valido")?;
    let icon = format!("{exe_s},0");
    let class = |p: &str| format!(r"Classes\{p}");
    let doc = at.key(&class(ID))?;
    doc.set_string("", if english { "PDF document" } else { "Documento PDF" })?;
    at.key(&class(&format!(r"{ID}\DefaultIcon")))?.set_string("", &icon)?;
    at.key(&class(&format!(r"{ID}\shell\open\command")))?.set_string("", format!("\"{exe_s}\" \"%1\""))?;
    at.key(&class(r".pdf\OpenWithProgids"))?.set_string(ID, "")?;
    let cap = at.key(r"turboPDF\Capabilities")?;
    cap.set_string("ApplicationName", "turboPDF")?;
    cap.set_string("ApplicationDescription", if english { "Reads, edits and converts PDFs" } else { "Legge, modifica e converte i PDF" })?;
    at.key(r"turboPDF\Capabilities\FileAssociations")?.set_string(".pdf", ID)?;
    at.key("RegisteredApplications")?.set_string("turboPDF", format!(r"{}\turboPDF\Capabilities", at.software))?;

    let menu = class(r"SystemFileAssociations\.pdf\shell\turboPDF");
    let k = at.key(&menu)?;
    k.set_string("MUIVerb", "turboPDF")?;
    k.set_string("Icon", &icon)?;
    k.set_string("SubCommands", "")?;
    for (i, (arg, it, en)) in VERBS.iter().enumerate() {
        let v = format!(r"{menu}\shell\{:02}{arg}", i + 1);
        at.key(&v)?.set_string("MUIVerb", if english { en } else { it })?;
        at.key(&format!(r"{v}\command"))?.set_string("", format!("\"{exe_s}\" --azione {arg} \"%1\""))?;
    }
    for ext in IMPORTABLE {
        let v = class(&format!(r"SystemFileAssociations\{ext}\shell\turboPDF"));
        let k = at.key(&v)?;
        k.set_string("MUIVerb", if english { "Create PDF with turboPDF" } else { "Crea PDF con turboPDF" })?;
        k.set_string("Icon", &icon)?;
        at.key(&format!(r"{v}\command"))?.set_string("", format!("\"{exe_s}\" --azione crea \"%1\""))?;
    }
    // «Invia a» consegna tutti i file scelti in una volta sola: il posto giusto per unire
    let [_, it, en] = at.links();
    std::fs::create_dir_all(&at.send_to)?;
    link(if english { &en } else { &it }, exe, "--azione unisci")?;
    changed();
    Ok(())
}

pub fn unregister(at: &Place) {
    at.drop_tree(&format!(r"Classes\{ID}"));
    at.drop_value(r"Classes\.pdf\OpenWithProgids", ID);
    at.drop_value("RegisteredApplications", "turboPDF");
    at.drop_tree("turboPDF");
    for ext in IMPORTABLE.iter().chain(&[".pdf"]) {
        at.drop_tree(&format!(r"Classes\SystemFileAssociations\{ext}\shell\turboPDF"));
    }
    for l in &at.links()[1..] { let _ = std::fs::remove_file(l); }
    changed();
}

/// Copia il programma dalla cartella `from` e lo registra. Aggiorna una copia precedente.
pub fn install(at: &Place, from: &Path, version: &str, english: bool) -> Result<PathBuf> {
    ensure!(from != at.programs, "turboPDF è già installato qui");
    for f in &FILES[..4] { ensure!(from.join(f).is_file(), "manca il file {f}: scarica di nuovo l'archivio completo") }
    std::fs::create_dir_all(&at.programs)?;
    let mut size = 0;
    for f in FILES.iter().filter(|f| from.join(f).is_file()) {
        let to = at.programs.join(f);
        // prima la copia intera accanto, poi lo scambio: un'interruzione non lascia un programma a metà
        let tmp = at.programs.join(format!("{f}.nuovo"));
        size += std::fs::copy(from.join(f), &tmp).with_context(|| format!("copia di {f}"))?;
        std::fs::rename(&tmp, &to).with_context(|| format!("{f} è in uso: chiudi turboPDF e riprova"))?;
    }
    let exe = at.programs.join(FILES[0]);
    std::fs::create_dir_all(&at.start_menu)?;
    link(&at.links()[0], &exe, "")?;
    register(at, &exe, english)?;
    let k = at.key(UNINSTALL)?;
    let exe_s = exe.display();
    k.set_string("DisplayName", "turboPDF")?;
    k.set_string("DisplayVersion", version)?;
    k.set_string("Publisher", "turboPDF")?;
    k.set_string("DisplayIcon", format!("{exe_s},0"))?;
    k.set_string("InstallLocation", at.programs.to_str().context("percorso")?)?;
    k.set_string("UninstallString", format!("\"{exe_s}\" --disinstalla"))?;
    k.set_u32("EstimatedSize", (size / 1024) as u32)?;
    k.set_u32("NoModify", 1)?;
    k.set_u32("NoRepair", 1)?;
    Ok(exe)
}

/// Toglie registrazioni e, se `running` è la copia installata, anche i suoi file. Preferenze e documenti restano.
pub fn uninstall(at: &Place, running: &Path) -> Result<()> {
    unregister(at);
    let _ = std::fs::remove_file(&at.links()[0]);
    at.drop_tree(UNINSTALL);
    if running.parent() != Some(at.programs.as_path()) { return Ok(()) }
    for f in FILES {
        let p = at.programs.join(f);
        if !p.exists() || std::fs::remove_file(&p).is_ok() { continue }
        // un programma in esecuzione non si cancella ma si può spostare
        std::fs::rename(&p, std::env::temp_dir().join(format!("turboPDF-tolto-{}-{f}", std::process::id()))).with_context(|| format!("{f} è in uso: chiudi turboPDF e riprova"))?;
    }
    // solo se vuota: un file che non è nostro non si tocca
    let _ = std::fs::remove_dir(&at.programs);
    Ok(())
}

fn changed() {
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) }
}

fn link(at: &Path, exe: &Path, args: &str) -> Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        l.SetPath(&HSTRING::from(exe))?;
        l.SetArguments(&HSTRING::from(args))?;
        l.SetIconLocation(&HSTRING::from(exe), 0)?;
        if let Some(d) = exe.parent() { l.SetWorkingDirectory(&HSTRING::from(d))? }
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(at), true)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn installs_and_leaves_nothing_behind() {
        let id = std::process::id();
        let root = std::env::temp_dir().join(format!("turbopdf-installa-{id}"));
        let at = Place { software: format!(r"Software\turboPDF-prova-{id}"), programs: root.join("Programmi"), start_menu: root.join("Start"), send_to: root.join("Invia") };
        let from = root.join("zip");
        std::fs::create_dir_all(&from).unwrap();
        for f in &FILES[..4] { std::fs::write(from.join(f), f).unwrap() }
        // una voce di un altro programma deve sopravvivere
        at.key(r"Classes\.pdf\OpenWithProgids").unwrap().set_string("Altro.Document", "").unwrap();

        let exe = install(&at, &from, "0.1.0", false).unwrap();
        install(&at, &from, "0.1.1", false).unwrap();
        let cmd = at.key(&format!(r"Classes\{ID}\shell\open\command")).unwrap().get_string("").unwrap();
        assert_eq!(cmd, format!("\"{}\" \"%1\"", exe.display()));
        assert_eq!(at.key(UNINSTALL).unwrap().get_string("DisplayVersion").unwrap(), "0.1.1");
        assert!(at.links()[0].is_file() && at.links()[1].is_file());

        uninstall(&at, &exe).unwrap();
        assert!(!at.programs.exists() && !at.links().iter().any(|l| l.exists()));
        assert!(at.key(r"Classes\.pdf\OpenWithProgids").unwrap().get_string("Altro.Document").is_ok());
        for gone in [format!(r"Classes\{ID}"), "turboPDF".into(), UNINSTALL.into(), r"Classes\SystemFileAssociations\.docx\shell\turboPDF".into()] {
            assert!(CURRENT_USER.open(format!(r"{}\{gone}", at.software)).is_err(), "{gone}");
        }
        CURRENT_USER.remove_tree(&at.software).unwrap();
        std::fs::remove_dir_all(&root).unwrap();
    }
}
