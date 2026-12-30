use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use turbopdf_core::{FindOptions, page::Outline};
use turbopdf_core::range::pages;
use turbopdf_cos::annot::{self, Shape, Style};
use turbopdf_cos::Editor;
use turbopdf_render::{Config, DocId, Pool, Source};

use crate::args::Args;

pub struct Open {
    pub pool: Pool,
    pub doc: DocId,
    pub sizes: Vec<(f32, f32)>,
}

pub fn open(path: &Path, password: Option<String>) -> Result<Open> {
    let pool = Pool::start(Config::find()?)?;
    let doc = pool.add(Source::File(std::path::absolute(path)?.to_string_lossy().into_owned()), password);
    let sizes = pool.sizes(doc).with_context(|| path.display().to_string())?;
    Ok(Open { pool, doc, sizes })
}

pub fn info(mut a: Args) -> Result<()> {
    let pw = a.opt("--password")?;
    let path = a.path("il PDF")?;
    a.end()?;
    let o = open(&path, pw.clone())?;
    println!("pagine: {}", o.sizes.len());
    if let Some((w, h)) = o.sizes.first() { println!("prima pagina: {:.0} × {:.0} mm", w * 25.4 / 72.0, h * 25.4 / 72.0) }
    let e = Editor::open(&path, pw.as_deref())?;
    println!("protetto: {}", e.doc().encryption_state.is_some());
    println!("firmato: {}{}", e.is_signed(), e.certification().map_or(String::new(), |l| format!(" (certificato, livello {l})")));
    let outline: Vec<Outline> = o.pool.outline(o.doc)?;
    println!("voci dell'indice: {}", outline.len());
    for v in outline.iter().take(200) {
        println!("{}{} {}", "  ".repeat(v.level as usize + 1), v.title, v.page.map_or(String::new(), |p| format!("· {}", p + 1)));
    }
    Ok(())
}

pub fn text(mut a: Args) -> Result<()> {
    let (pw, sel) = (a.opt("--password")?, a.opt("--pagine")?);
    let o = open(&a.path("il PDF")?, pw)?;
    a.end()?;
    for p in pages(sel.as_deref(), o.sizes.len())? {
        println!("{}\u{c}", o.pool.text(o.doc, p as u32)?.all());
    }
    Ok(())
}

pub fn find(mut a: Args) -> Result<()> {
    let pw = a.opt("--password")?;
    let opt = FindOptions { case: a.flag("--maiuscole"), whole_word: a.flag("--parola-intera") };
    let path = a.path("il PDF")?;
    let q = a.next().context("mancano le parole da cercare")?;
    a.end()?;
    let o = open(&path, pw)?;
    let mut n = 0;
    for p in 0..o.sizes.len() as u32 {
        let t = o.pool.text(o.doc, p)?;
        for r in t.find(&q, opt) {
            n += 1;
            let ctx = t.text(r.start.saturating_sub(30)..r.end + 30).replace('\n', " ");
            println!("p. {}: …{ctx}…", p + 1);
        }
    }
    println!("{n} risultati");
    Ok(())
}

pub fn render(mut a: Args) -> Result<()> {
    let (pw, sel, dpi) = (a.opt("--password")?, a.opt("--pagine")?, a.num("--dpi", 150.0f32)?);
    let dir = PathBuf::from(a.opt("--in")?.context("manca --in <cartella>")?);
    let o = open(&a.path("il PDF")?, pw)?;
    a.end()?;
    std::fs::create_dir_all(&dir)?;
    for p in pages(sel.as_deref(), o.sizes.len())? {
        let (w, h, mut px) = o.pool.image(o.doc, p as u32, o.sizes[p], dpi / 72.0, true)?;
        px.chunks_exact_mut(4).for_each(|c| c.swap(0, 2));
        let out = dir.join(format!("pagina-{:04}.png", p + 1));
        image::save_buffer(&out, &px, w, h, image::ColorType::Rgba8)?;
        println!("{}", out.display());
    }
    Ok(())
}

pub fn comments(mut a: Args) -> Result<()> {
    let pw = a.opt("--password")?;
    let e = Editor::open(&a.path("il PDF")?, pw.as_deref())?;
    a.end()?;
    for (i, p) in e.page_ids().into_iter().enumerate() {
        for c in annot::list(e.doc(), p) {
            println!("p. {} {} {} {}: {}", i + 1, c.kind, c.author, c.date, c.contents);
        }
    }
    Ok(())
}

pub fn annotate(mut a: Args) -> Result<()> {
    let (pw, q, out) = (a.opt("--password")?, a.opt("--cerca")?.context("manca --cerca")?, a.out()?);
    let kind = a.opt("--tipo")?.unwrap_or_else(|| "evidenzia".into());
    let note = a.opt("--testo")?.unwrap_or_default();
    let path = a.path("il PDF")?;
    a.end()?;
    let o = open(&path, pw.clone())?;
    let mut e = Editor::open(&path, pw.as_deref())?;
    let ids = e.page_ids();
    let mut n = 0;
    for (p, id) in ids.iter().enumerate() {
        let t = o.pool.text(o.doc, p as u32)?;
        for r in t.find(&q, FindOptions::default()) {
            let rs = t.rects(r);
            let shape = match kind.as_str() {
                "evidenzia" => Shape::Highlight(rs),
                "sottolinea" => Shape::Underline(rs),
                "barra" => Shape::Strike(rs),
                k => anyhow::bail!("tipo sconosciuto: {k}"),
            };
            e.annotate(*id, &shape, &Style::default(), &note, "turboPDF")?;
            n += 1;
        }
    }
    let kind = e.save_kind();
    save_as(&mut e, &path, &out, kind)?;
    println!("{n} commenti, {kind:?}");
    Ok(())
}

/// Salva altrove: un salvataggio in coda parte da una copia dell'originale.
pub fn save_as(e: &mut Editor, _from: &Path, out: &Path, kind: turbopdf_cos::SaveKind) -> Result<()> {
    e.save(out, kind)
}

pub fn print(mut a: Args) -> Result<()> {
    let (pw, name, file, sel, copies) = (a.opt("--password")?, a.opt("--stampante")?, a.opt("--su-file")?.map(PathBuf::from), a.opt("--pagine")?, a.num("--copie", 1u32)?);
    let path = a.path("il PDF")?;
    a.end()?;
    let o = open(&path, pw)?;
    let list = pages(sel.as_deref(), o.sizes.len())?.into_iter().map(|p| p as u32).collect();
    let printer = turbopdf_win::print::named(name.as_deref(), list, copies)?;
    let file = file.map(std::path::absolute).transpose()?;
    let title = path.file_name().unwrap_or_default().to_string_lossy();
    turbopdf_win::print::run(&printer, &title, file.as_deref(), |p| o.sizes[p as usize], |p, k| o.pool.image(o.doc, p, o.sizes[p as usize], k, true), || Ok(()))?;
    println!("{} pagine inviate", printer.pages.len() as u32 * copies);
    Ok(())
}
