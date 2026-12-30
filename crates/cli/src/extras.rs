//! Indice, proprietà, allegati, livelli, accessibilità, sostituzioni.
use std::path::PathBuf;

use anyhow::{Context, Result};
use turbopdf_core::{FindOptions, Job};
use turbopdf_cos::Editor;
use turbopdf_cos::extras::{self, Rule};

use crate::args::Args;
use crate::tools::pool;

fn save(e: &mut Editor, out: &std::path::Path) -> Result<()> {
    let k = e.save_kind();
    e.save(out, k)?;
    println!("scritto {}", out.display());
    Ok(())
}

pub fn outline(mut a: Args) -> Result<()> {
    let (pw, make) = (a.opt("--password")?, a.flag("--da-titoli"));
    let out = if make { Some(a.out()?) } else { None };
    let path = a.path("il PDF")?;
    a.end()?;
    let mut e = Editor::open(&path, pw.as_deref())?;
    if let Some(out) = out {
        let shown = turbopdf_batch::Shown::file(&pool()?, &path, pw.as_deref())?;
        let l = turbopdf_batch::headings(&shown, &Job::default())?;
        anyhow::ensure!(!l.is_empty(), "non ho riconosciuto titoli in questo documento");
        e.run("Indice", |tx| extras::set_outline(tx, &l))?;
        save(&mut e, &out)?;
    }
    for b in extras::outline(e.doc()) {
        println!("{}{} {}", "  ".repeat(b.level as usize), b.title, b.page.map_or(String::new(), |p| format!("· {}", p + 1)));
    }
    Ok(())
}

pub fn properties(mut a: Args) -> Result<()> {
    let pw = a.opt("--password")?;
    let new = [a.opt("--titolo")?, a.opt("--autore")?, a.opt("--oggetto")?, a.opt("--parole")?, a.opt("--lingua")?];
    let out = if new.iter().any(Option::is_some) { Some(a.out()?) } else { None };
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    let mut p = extras::properties(e.doc());
    if let Some(out) = out {
        for (at, v) in [&mut p.title, &mut p.author, &mut p.subject, &mut p.keywords, &mut p.language].into_iter().zip(new) { if let Some(v) = v { *at = v } }
        e.run("Proprietà", |tx| extras::set_properties(tx, &p))?;
        save(&mut e, &out)?;
    }
    let p = extras::properties(e.doc());
    for (k, v) in [("titolo", p.title), ("autore", p.author), ("oggetto", p.subject), ("parole chiave", p.keywords), ("lingua", p.language), ("programma", p.program), ("creato", p.created), ("modificato", p.changed), ("versione PDF", p.version)] { println!("{k}: {v}") }
    Ok(())
}

pub fn attachments(mut a: Args) -> Result<()> {
    let (pw, dir, add, del) = (a.opt("--password")?, a.opt("--estrai")?, a.opt("--aggiungi")?, a.opt("--togli")?);
    let out = if add.is_some() || del.is_some() { Some(a.out()?) } else { None };
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    if let Some(f) = add.map(PathBuf::from) {
        let b = std::fs::read(&f).with_context(|| f.display().to_string())?;
        e.run("Allega", |tx| extras::attach(tx, &f.file_name().unwrap_or_default().to_string_lossy(), b, ""))?;
    }
    if let Some(n) = del {
        let id = extras::attachments(e.doc()).into_iter().find(|x| x.name == n).with_context(|| format!("«{n}» non è fra gli allegati"))?.data;
        e.run("Togli allegato", |tx| extras::detach(tx, id))?;
    }
    if let Some(out) = out { save(&mut e, &out)? }
    for x in extras::attachments(e.doc()) {
        println!("{} ({} byte){}", x.name, x.size, if x.note.is_empty() { String::new() } else { format!(": {}", x.note) });
        if let Some(d) = &dir {
            std::fs::create_dir_all(d)?;
            // il nome arriva dal PDF: non deve poter uscire dalla cartella
            let (stem, ext) = x.name.rsplit_once('.').unwrap_or((&x.name, "bin"));
            let ext: String = ext.chars().filter(|c| c.is_alphanumeric()).collect();
            let to = turbopdf_batch::free_name(std::path::Path::new(d), stem, &ext);
            std::fs::write(&to, extras::attachment_bytes(e.doc(), x.data)?)?;
            println!("  {}", to.display());
        }
    }
    Ok(())
}

pub fn layers(mut a: Args) -> Result<()> {
    let (pw, on, off) = (a.opt("--password")?, a.opt("--mostra")?, a.opt("--nascondi")?);
    let out = if on.is_some() || off.is_some() { Some(a.out()?) } else { None };
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    for (n, v) in [(on, true), (off, false)] {
        let Some(n) = n else { continue };
        let id = extras::layers(e.doc()).into_iter().find(|l| l.name == n).with_context(|| format!("«{n}» non è un livello"))?.id;
        e.run("Livelli", |tx| extras::show_layer(tx, id, v))?;
    }
    if let Some(out) = out { save(&mut e, &out)? }
    extras::layers(e.doc()).iter().for_each(|l| println!("[{}] {}", if l.on { "x" } else { " " }, l.name));
    Ok(())
}

pub fn accessibility(mut a: Args) -> Result<()> {
    let (pw, fix, title, lang) = (a.opt("--password")?, a.flag("--correggi"), a.opt("--titolo")?, a.opt("--lingua")?);
    let out = if fix { Some(a.out()?) } else { None };
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    if let Some(out) = out {
        e.run("Accessibilità", |tx| extras::fix_accessibility(tx, title.as_deref().unwrap_or(""), lang.as_deref().unwrap_or("")))?;
        save(&mut e, &out)?;
    }
    for c in extras::accessibility(e.doc()) {
        let s = match c.rule {
            Rule::Tagged => "struttura per i lettori di schermo", Rule::Language => "lingua dichiarata", Rule::Title => "titolo del documento", Rule::ShowTitle => "titolo mostrato nella finestra", Rule::Text => "pagine con testo leggibile",
            Rule::Figures => "figure con descrizione", Rule::Fields => "campi con etichetta", Rule::TabOrder => "ordine di tabulazione", Rule::Bookmarks => "indice nei documenti lunghi", Rule::Reading => "lettura consentita dalla protezione",
        };
        println!("[{}] {s}{}", if c.ok { "ok" } else { "no" }, if c.count > 1 { format!(" ({} casi)", c.count) } else { String::new() });
    }
    println!("Superare questi controlli non basta: ordine di lettura e descrizioni li giudica una persona.");
    Ok(())
}

pub fn replace(mut a: Args) -> Result<()> {
    let (pw, find, with) = (a.opt("--password")?, a.opt("--trova")?.context("manca --trova")?, a.opt("--con")?.context("manca --con")?);
    let o = FindOptions { case: a.flag("--maiuscole"), whole_word: a.flag("--parola-intera") };
    let out = a.out()?;
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    let (n, note) = turbopdf_batch::replace_all(&mut e, &find, &with, o, &Job::default())?;
    println!("{n} sostituzioni. {note}");
    if n > 0 { save(&mut e, &out)? }
    Ok(())
}

pub fn structure(mut a: Args) -> Result<()> {
    let (pw, title, lang, declare) = (a.opt("--password")?, a.opt("--titolo")?, a.opt("--lingua")?.context("manca --lingua, per esempio it")?, a.flag("--dichiara"));
    let out = a.out()?;
    let path = a.path("il PDF")?;
    a.end()?;
    let mut e = Editor::open(&path, pw.as_deref())?;
    let shown = turbopdf_batch::Shown::file(&pool()?, &path, pw.as_deref())?;
    let title = title.unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into_owned());
    let r = turbopdf_batch::tag(&mut e, &shown, &title, &lang, declare, &Job::default())?;
    println!("{} elementi, {} figure di cui {} da descrivere, {} campi senza etichetta", r.elements, r.figures, r.undescribed, r.nameless_fields);
    r.notes.iter().for_each(|n| println!("nota: {n}"));
    save(&mut e, &out)
}

pub fn heard(mut a: Args) -> Result<()> {
    let pw = a.opt("--password")?;
    let e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    for h in turbopdf_cos::tag::read(e.doc(), 100_000) { println!("{}{} {}", "  ".repeat(h.depth), h.role, h.text) }
    Ok(())
}

pub fn figures(mut a: Args) -> Result<()> {
    use turbopdf_cos::tag;
    let (pw, n, text) = (a.opt("--password")?, a.num("--descrivi", 0usize)?, a.opt("--testo")?);
    let out = if n > 0 { Some(a.out()?) } else { None };
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    if let Some(out) = out {
        let f = tag::figures(e.doc()).into_iter().nth(n - 1).with_context(|| format!("la figura {n} non c'è"))?;
        e.run("Descrizione", |tx| tag::describe(tx, f.id, &text.unwrap_or_default()))?;
        save(&mut e, &out)?;
    }
    for (i, f) in tag::figures(e.doc()).iter().enumerate() {
        println!("{} p. {}: {}", i + 1, f.page.map_or("?".into(), |p| (p + 1).to_string()), if f.alt.is_empty() { "(senza descrizione)" } else { &f.alt });
    }
    Ok(())
}
