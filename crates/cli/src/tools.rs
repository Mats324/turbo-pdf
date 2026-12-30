use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result, bail, ensure};
use turbopdf_batch::{Op, Split};
use turbopdf_core::{Job, range};
use turbopdf_cos::overlay::{Mark, Place};
use turbopdf_cos::redact::Style;
use turbopdf_cos::secure::Allow;
use turbopdf_cos::{Editor, SaveKind, compress, pages as pg};
use turbopdf_render::{Config, Pool};

use crate::args::Args;

pub fn pool() -> Result<Arc<Pool>> {
    Ok(Arc::new(Pool::start(Config::find()?)?))
}

pub fn merge(mut a: Args) -> Result<()> {
    let out = a.out()?;
    let files: Vec<_> = a.rest()?.into_iter().map(|f| (f, None)).collect();
    let mut e = turbopdf_batch::merge(&files, &Job::default())?;
    e.save(&out, SaveKind::Rewrite)?;
    println!("{} pagine da {} file", e.page_ids().len(), files.len());
    Ok(())
}

pub fn split(mut a: Args) -> Result<()> {
    let (pw, dir, n, g) = (a.opt("--password")?, a.opt("--in")?.context("manca --in <cartella>")?, a.opt("--ogni")?, a.opt("--gruppi")?);
    let how = match (n, g, a.flag("--segnalibri")) {
        (Some(n), ..) => Split::Every(n.parse().context("--ogni vuole un numero")?),
        (_, Some(g), _) => Split::Ranges(g),
        (.., true) => Split::Outline,
        _ => bail!("indica --ogni, --segnalibri o --gruppi"),
    };
    let f = a.path("il PDF")?;
    a.end()?;
    let e = Editor::open(&f, pw.as_deref())?;
    for p in turbopdf_batch::split(&e, &how, &PathBuf::from(dir), &f.file_stem().unwrap_or_default().to_string_lossy(), &Job::default())? {
        println!("{}", p.display());
    }
    Ok(())
}

pub fn extract(mut a: Args) -> Result<()> {
    let (pw, sel, out) = (a.opt("--password")?, a.opt("--pagine")?.context("manca --pagine")?, a.out()?);
    let e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    let ids = e.page_ids();
    let list: Vec<_> = range::pages(Some(&sel), ids.len())?.into_iter().map(|i| ids[i]).collect();
    pg::extract(e.doc(), &list)?.save(&out, SaveKind::Rewrite)?;
    println!("{} pagine", list.len());
    Ok(())
}

pub fn sheet(name: &str) -> Result<(f32, f32)> {
    Ok(match name.to_lowercase().as_str() {
        "a3" => (842.0, 1191.0),
        "a4" => (595.0, 842.0),
        "a5" => (420.0, 595.0),
        "lettera" | "letter" => (612.0, 792.0),
        n => bail!("formato sconosciuto: {n}"),
    })
}

pub fn pages(mut a: Args) -> Result<()> {
    let (pw, out, sel) = (a.opt("--password")?, a.out()?, a.opt("--pagine")?);
    let (rot, del, dup, fmt, nup) = (a.opt("--ruota")?, a.opt("--elimina")?, a.opt("--duplica")?, a.opt("--formato")?, a.opt("--per-foglio")?);
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    let n = e.page_ids().len();
    let list = range::pages(sel.as_deref(), n)?;
    if let Some(r) = rot {
        let q: i64 = r.parse().context("--ruota vuole 90, 180 o 270")?;
        ensure!(q % 90 == 0, "--ruota vuole un multiplo di 90");
        e.run("Ruota", |tx| pg::rotate(tx, &list, q / 90))?;
    }
    if let Some(f) = fmt {
        let s = sheet(&f)?;
        e.run("Formato", |tx| pg::resize(tx, &list, s))?;
    }
    if let Some(d) = dup {
        let d = range::pages(Some(&d), n)?;
        e.run("Duplica", |tx| pg::duplicate(tx, &d))?;
    }
    if let Some(d) = del {
        let d = range::pages(Some(&d), n)?;
        e.run("Elimina", |tx| pg::delete(tx, &d))?;
    }
    if let Some(s) = nup {
        let (c, r) = s.split_once('x').and_then(|(c, r)| Some((c.parse().ok()?, r.parse().ok()?))).context("--per-foglio vuole per esempio 2x2")?;
        let sheet = if c > r { (842.0, 595.0) } else { (595.0, 842.0) };
        e.run("Più pagine per foglio", |tx| pg::n_up(tx, c, r, sheet))?;
    }
    let k = e.save_kind();
    e.save(&out, k)?;
    println!("{} pagine", e.page_ids().len());
    Ok(())
}

fn operation(cmd: &str, a: &mut Args) -> Result<Op> {
    Ok(match cmd {
        "comprimi" => Op::Compress(match a.opt("--livello")?.as_deref() {
            Some("leggero") => compress::Options::LIGHT,
            None | Some("medio") => compress::Options::MEDIUM,
            Some("forte") => compress::Options::STRONG,
            Some(l) => bail!("livello sconosciuto: {l}"),
        }),
        "proteggi" => {
            let no = a.opt("--vieta")?.unwrap_or_default();
            let ok = |k: &str| !no.split(',').any(|v| v.trim() == k);
            Op::Protect { open: a.opt("--apri")?.unwrap_or_default(), owner: a.opt("--proprietario")?.unwrap_or_default(), allow: Allow { print: ok("stampa"), copy: ok("copia"), edit: ok("modifica"), comment: ok("commenti") } }
        }
        "sproteggi" => Op::Unprotect,
        "filigrana" => Op::Mark(Mark::Watermark { text: a.opt("--testo")?.context("manca --testo")?.replace("\\n", "\n"), picture: None, color: [0.5; 3], opacity: a.num("--opacita", 0.25)?, angle: a.num("--angolo", 45.0)?, under: a.flag("--sotto") }),
        "righe" => Op::Mark(Mark::Line {
            text: a.opt("--testo")?.context("manca --testo")?,
            place: match a.opt("--dove")?.as_deref() {
                Some("alto-sinistra") => Place::TopLeft,
                Some("alto") => Place::Top,
                Some("alto-destra") => Place::TopRight,
                Some("basso-sinistra") => Place::BottomLeft,
                Some("basso-destra") => Place::BottomRight,
                None | Some("basso") => Place::Bottom,
                Some(d) => bail!("posizione sconosciuta: {d}"),
            },
            size: a.num("--corpo", 9.0)?, color: [0.2; 3], margin: a.num("--margine", 24.0)?, first: a.num("--inizio", 1)?, digits: a.num("--cifre", 6)?,
        }),
        "appiattisci" => Op::Flatten,
        "pulisci" => Op::CleanMetadata,
        "togli-vuote" => Op::DropBlank,
        "censura" => Op::Redact { terms: a.opt("--termini")?.context("manca --termini")?.split(';').map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect(), style: Style { label: a.opt("--scritta")?.unwrap_or_default(), ..Style::default() } },
        "ocr" => Op::Ocr { language: a.opt("--lingua")?.unwrap_or_default(), editable: a.flag("--modificabile") },
        "pdfa" => Op::PdfA,
        "crea" => Op::Import,
        "esporta" => { let f = a.opt("--formato")?.context("manca --formato")?; Op::Export(turbopdf_batch::convert::Format::parse(&f).with_context(|| format!("formato sconosciuto: {f}"))?) }
        _ => bail!("operazione sconosciuta: {cmd}"),
    })
}

pub fn batch(cmd: &str, mut a: Args) -> Result<()> {
    let (pw, dir) = (a.opt("--password")?, a.opt("--in")?.map(PathBuf::from));
    let op = if cmd == "sequenza" {
        let steps = a.opt("--passi")?.context("manca --passi, per esempio: ocr,comprimi,pdfa")?;
        Op::Steps(steps.split(',').map(|s| operation(s.trim(), &mut a)).collect::<Result<_>>()?)
    } else {
        operation(cmd, &mut a)?
    };
    let files = a.rest()?;
    ensure!(!files.is_empty(), "nessun file");
    let pool = pool()?;
    let mut bad = 0;
    for f in &files {
        let out = dir.clone().unwrap_or_else(|| f.parent().map(PathBuf::from).unwrap_or_default());
        match turbopdf_batch::file(&pool, &op, f, pw.as_deref(), &out, &Job::default()) {
            Ok((o, note)) => println!("{} -> {}: {note}", f.display(), o.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")),
            Err(e) => {
                bad += 1;
                eprintln!("{}: {e:#}", f.display());
            }
        }
    }
    ensure!(bad == 0, "{bad} file su {} non riusciti", files.len());
    Ok(())
}

fn quote(s: &str) -> String {
    if s.contains([';', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.into() }
}

pub fn fields(mut a: Args) -> Result<()> {
    let (pw, csv) = (a.opt("--password")?, a.flag("--csv"));
    let e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    for f in e.fields() {
        if csv {
            println!("{};{}", quote(&f.name), quote(&f.value));
        } else {
            let states: Vec<_> = f.widgets.iter().map(|w| w.on.as_str()).collect();
            let extra = match &f.kind {
                turbopdf_cos::field::Kind::Check | turbopdf_cos::field::Kind::Radio => format!(" [{}]", states.join(", ")),
                turbopdf_cos::field::Kind::Choice { options, .. } => format!(" [{}]", options.iter().map(|o| o.1.as_str()).collect::<Vec<_>>().join(", ")),
                _ => String::new(),
            };
            println!("{} = {}{extra}", f.name, f.value);
        }
    }
    Ok(())
}

pub fn fill(mut a: Args) -> Result<()> {
    let (pw, out, csv) = (a.opt("--password")?, a.out()?, a.opt("--csv")?);
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    let mut v: Vec<(String, String)> = Vec::new();
    if let Some(c) = csv {
        v.extend(turbopdf_core::csv::parse(&std::fs::read_to_string(c)?).into_iter().filter(|r| r.len() >= 2).map(|r| (r[0].clone(), r[1].clone())));
    }
    for p in a.rest()? {
        let s = p.to_string_lossy().into_owned();
        let (k, x) = s.split_once('=').with_context(|| format!("«{s}» non è nome=valore"))?;
        v.push((k.into(), x.into()));
    }
    let lost = e.fill(&v)?;
    let k = e.save_kind();
    e.save(&out, k)?;
    println!("{} campi compilati{}", v.len() - lost.len(), if lost.is_empty() { String::new() } else { format!(", non trovati: {}", lost.join(", ")) });
    Ok(())
}

pub fn blocks(mut a: Args) -> Result<()> {
    let (pw, p) = (a.opt("--password")?, a.num("--pagina", 1usize)?);
    let e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    for (i, b) in turbopdf_cos::edit::read(e.doc(), e.page_id(p.max(1) - 1)?)?.blocks.iter().enumerate() {
        let f = b.main_face();
        println!("[{i}] {:?} {:.1}pt {} {:?}: {}", b.align, f.size, f.look.family, (b.rect.l as i32, b.rect.b as i32, b.rect.r as i32, b.rect.t as i32), b.text);
    }
    Ok(())
}

pub fn rewrite(mut a: Args) -> Result<()> {
    let (pw, p, out) = (a.opt("--password")?, a.num("--pagina", 1usize)?, a.out()?);
    let (index, text, find, with) = (a.opt("--paragrafo")?, a.opt("--testo")?, a.opt("--trova")?, a.opt("--sostituisci")?);
    let mut e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    let id = e.page_id(p.max(1) - 1)?;
    let blocks = turbopdf_cos::edit::read(e.doc(), id)?.blocks;
    let (i, new) = match (index, text, find, with) {
        (Some(i), Some(t), ..) => (i.parse().context("--paragrafo vuole un numero")?, t.replace("\\n", "\n")),
        (_, _, Some(f), Some(w)) => { let i = blocks.iter().position(|b| b.text.contains(&f)).with_context(|| format!("«{f}» non è in nessun paragrafo"))?; (i, blocks[i].text.replacen(&f, &w, 1)) }
        _ => bail!("indica --paragrafo e --testo, oppure --trova e --sostituisci"),
    };
    let r = e.run("Modifica testo", |tx| turbopdf_cos::edit::replace(tx, id, i, &new, &Default::default()))?;
    let k = e.save_kind();
    e.save(&out, k)?;
    let notes = [(r.shrunk > 0).then(|| format!("corpo ridotto del {}%", r.shrunk)), r.overlaps.then(|| "copre il testo che segue".into()), r.loose_rules.then(|| "sottolineature non spostate".into())];
    notes.into_iter().flatten().for_each(|n| println!("nota: {n}"));
    println!("righe {:+}{}", r.extra_lines, if r.substituted.is_empty() { String::new() } else { format!(", caratteri con font di riserva: {}", r.substituted) });
    Ok(())
}

pub fn compare(mut a: Args) -> Result<()> {
    let out = a.out()?;
    let (x, y) = (a.path("il primo PDF")?, a.path("il secondo PDF")?);
    a.end()?;
    let mut c = turbopdf_batch::convert::compare(&pool()?, &x, &y, &Job::default())?;
    c.report.save(&out, SaveKind::Rewrite)?;
    println!("parole tolte: {}, aggiunte: {}", c.removed, c.added);
    Ok(())
}

pub fn languages(a: Args) -> Result<()> {
    use turbopdf_ocr::Engine as _;
    a.end()?;
    turbopdf_ocr::Windows.languages()?.iter().for_each(|l| println!("{} {}", l.0, l.1));
    Ok(())
}

pub fn certs(a: Args) -> Result<()> {
    a.end()?;
    for c in turbopdf_sign::list()? {
        println!("{} (da {}), scade {}{}", c.subject, c.issuer, c.until, if c.expired { ", SCADUTO" } else { "" });
    }
    Ok(())
}

pub fn sign(mut a: Args) -> Result<()> {
    let (out, page, reason, place, stamp, certify) = (a.out()?, a.num("--pagina", 1usize)?, a.opt("--motivo")?.unwrap_or_default(), a.opt("--luogo")?.unwrap_or_default(), a.opt("--marca")?, a.opt("--certifica")?);
    let cert = match (a.opt("--pfx")?, a.opt("--certificato")?) {
        (Some(f), _) => turbopdf_sign::from_file(&PathBuf::from(f), &a.opt("--pfx-password")?.unwrap_or_default())?,
        (_, Some(n)) => turbopdf_sign::list()?.into_iter().find(|c| c.subject.contains(&n)).with_context(|| format!("nessun certificato «{n}»"))?,
        _ => bail!("indica --certificato o --pfx"),
    };
    let mut e = Editor::open(&a.path("il PDF")?, None)?;
    a.end()?;
    let g = turbopdf_cos::util::page_geom(e.doc(), e.page_id(page.max(1) - 1)?);
    let (w, h) = g.size();
    turbopdf_sign::sign(&mut e, &turbopdf_sign::Request { cert: &cert, page: page.max(1) - 1, rect: Some(g.rect_to_page(w - 236.0, h - 96.0, 200.0, 60.0)), field: None, reason: &reason, place: &place, timestamp: stamp.as_deref(), certify: certify.map(|c| c.parse()).transpose()? }, &out)?;
    println!("firmato da {}", cert.subject);
    Ok(())
}

pub fn verify(mut a: Args) -> Result<()> {
    let f = a.path("il PDF")?;
    a.end()?;
    let v = turbopdf_sign::verify(&std::fs::read(f)?)?;
    if v.is_empty() { println!("nessuna firma digitale") }
    for s in v {
        println!("{} | integra: {} | certificato: {:?} (da {}) | copre tutto il file: {} | {}{}", s.signer, s.intact, s.trust, s.issuer, s.covers_all, s.date, if s.timestamped { " con marca temporale" } else { "" });
    }
    Ok(())
}

pub fn detect(mut a: Args) -> Result<()> {
    let out = a.out()?;
    let f = a.path("il PDF")?;
    a.end()?;
    let mut e = Editor::open(&f, None)?;
    let shown = turbopdf_batch::Shown::file(&pool()?, &f, None)?;
    let taken: Vec<String> = e.fields().into_iter().map(|f| f.name).collect();
    let v = turbopdf_batch::convert::detect_fields(&shown, &taken, &Job::default())?;
    e.run("Trova campi", |tx| v.iter().try_for_each(|f| turbopdf_cos::field::create(tx, f).map(|_| ())))?;
    let k = e.save_kind();
    e.save(&out, k)?;
    v.iter().for_each(|f| println!("p. {} {}", f.page + 1, f.name));
    println!("{} campi", v.len());
    Ok(())
}
