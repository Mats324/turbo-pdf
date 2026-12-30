//! Documenti Office verso PDF con il programma che li ha creati: l'unica via fedele.
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail, ensure};

const NO_WINDOW: u32 = 0x0800_0000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum App {
    Word,
    Excel,
    PowerPoint,
}

pub fn app_for(p: &Path) -> Option<App> {
    match p.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "docx" | "doc" | "docm" | "dotx" | "rtf" | "odt" => Some(App::Word),
        "xlsx" | "xls" | "xlsm" | "xlsb" | "ods" => Some(App::Excel),
        "pptx" | "ppt" | "pptm" | "ppsx" | "odp" => Some(App::PowerPoint),
        _ => None,
    }
}

fn registered(prog: &str) -> bool {
    use windows::Win32::System::Registry::*;
    use windows::core::HSTRING;
    unsafe { RegGetValueW(HKEY_CLASSES_ROOT, &HSTRING::from(format!("{prog}\\CLSID")), None, RRF_RT_REG_SZ, None, None, None).is_ok() }
}
fn libre() -> Option<PathBuf> {
    ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os).map(|d| PathBuf::from(d).join("LibreOffice/program/soffice.exe")).find(|p| p.exists())
}

/// Le variabili d'ambiente portano i percorsi: nulla del nome del file finisce nel testo dello script.
const SCRIPT: &str = r#"
$ErrorActionPreference = 'Stop'
$in = $env:TURBOPDF_IN; $out = $env:TURBOPDF_OUT
$app = $null
try {
  switch ($env:TURBOPDF_APP) {
    'Word' {
      $app = New-Object -ComObject Word.Application
      $app.Visible = $false; $app.DisplayAlerts = 0; $app.AutomationSecurity = 3
      $d = $app.Documents.Open($in, $false, $true, $false, 'x')
      $d.ExportAsFixedFormat($out, 17, $false, 0, 0, 0, 0, 0, $true, $true, 1)
      $d.Close(0)
    }
    'Excel' {
      $app = New-Object -ComObject Excel.Application
      $app.Visible = $false; $app.DisplayAlerts = $false; $app.AutomationSecurity = 3
      $d = $app.Workbooks.Open($in, 0, $true, 5, 'x')
      $d.ExportAsFixedFormat(0, $out)
      $d.Close($false)
    }
    'PowerPoint' {
      $app = New-Object -ComObject PowerPoint.Application
      $app.AutomationSecurity = 3
      $d = $app.Presentations.Open($in, -1, 0, 0)
      $d.SaveAs($out, 32)
      $d.Close()
    }
  }
} finally { if ($app) { if ($env:TURBOPDF_APP -ne 'PowerPoint' -or $app.Presentations.Count -eq 0) { $app.Quit() }; [void][Runtime.InteropServices.Marshal]::ReleaseComObject($app) } }
"#;

/// Converte con Office, o con LibreOffice se Office non c'è. Macro disattivate, documento in sola lettura.
/// Restituisce il nome del programma usato.
pub fn to_pdf(input: &Path, out: &Path) -> Result<&'static str> {
    let app = app_for(input).context("non è un documento Office")?;
    let (input, out) = (std::path::absolute(input)?, std::path::absolute(out)?);
    ensure!(input.exists(), "{} non esiste", input.display());
    let (prog, name) = match app { App::Word => ("Word.Application", "Word"), App::Excel => ("Excel.Application", "Excel"), App::PowerPoint => ("PowerPoint.Application", "PowerPoint") };
    if registered(prog) {
        let mut c = Command::new("powershell.exe");
        c.args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT]).env("TURBOPDF_IN", &input).env("TURBOPDF_OUT", &out).env("TURBOPDF_APP", name);
        run(c, name)?;
        ensure!(out.exists(), "{name} non ha prodotto il PDF");
        return Ok(name);
    }
    if let Some(exe) = libre() {
        let dir = out.parent().context("cartella")?;
        // profilo a parte: non disturba un LibreOffice già aperto
        let tmp = std::env::temp_dir().join(format!("turbopdf-lo-{}", std::process::id()));
        std::fs::create_dir_all(&tmp)?;
        let mut c = Command::new(exe);
        c.arg(format!("-env:UserInstallation=file:///{}", tmp.join("profilo").to_string_lossy().replace('\\', "/"))).args(["--headless", "--convert-to", "pdf", "--outdir"]).arg(&tmp).arg(&input);
        run(c, "LibreOffice")?;
        let made = tmp.join(input.file_stem().context("nome")?).with_extension("pdf");
        ensure!(made.exists(), "LibreOffice non ha prodotto il PDF");
        std::fs::create_dir_all(dir)?;
        std::fs::copy(&made, &out)?;
        let _ = std::fs::remove_dir_all(&tmp);
        return Ok("LibreOffice");
    }
    bail!("per convertire questo file serve Microsoft Office o LibreOffice installato su questo PC")
}

fn run(mut c: Command, name: &str) -> Result<()> {
    let mut p = c.creation_flags(NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).spawn().with_context(|| format!("{name} non parte"))?;
    let mut err = p.stderr.take().context("canale")?;
    let read = std::thread::spawn(move || { let mut s = Vec::new(); let _ = err.read_to_end(&mut s); String::from_utf8_lossy(&s).into_owned() });
    let start = Instant::now();
    loop {
        if let Some(s) = p.try_wait()? {
            let msg = read.join().unwrap_or_default();
            ensure!(s.success(), "{name} non è riuscito ad aprire o convertire il file: {}", msg.lines().next().unwrap_or("nessun dettaglio").chars().take(300).collect::<String>());
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(180) {
            let _ = p.kill();
            bail!("{name} non ha risposto in tre minuti: forse aspetta una conferma. Apri il file a mano e riprova");
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}
