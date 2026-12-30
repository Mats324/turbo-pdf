//! Prova C: evidenziazione aggiunta con salvataggio incrementale.
//! Uso: annotate <ingresso> <uscita> [completo]   ("completo" riscrive tutto: controprova)
use std::time::Instant;

use anyhow::{Result, bail};
use lopdf::{Dictionary, Document, IncrementalDocument, Object, Stream, dictionary};

/// Livello DocMDP della certificazione, se presente: 1 nessuna modifica, 2 moduli, 3 anche annotazioni.
fn certification(doc: &Document) -> Option<i64> {
    let get = |o: &Object| -> Option<Dictionary> { doc.dereference(o).ok()?.1.as_dict().ok().cloned() };
    let perms = get(doc.catalog().ok()?.get(b"Perms").ok()?)?;
    let sig = get(perms.get(b"DocMDP").ok()?)?;
    let refs = doc.dereference(sig.get(b"Reference").ok()?).ok()?.1.as_array().ok()?.clone();
    let params = get(get(refs.first()?)?.get(b"TransformParams").ok()?)?;
    Some(params.get(b"P").and_then(Object::as_i64).unwrap_or(2))
}

fn highlight(new: &mut Document, page: lopdf::ObjectId, r: [f32; 4]) -> lopdf::ObjectId {
    let rect: Vec<Object> = r.iter().map(|v| (*v).into()).collect();
    let ap = new.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "BBox" => rect.clone(),
            "Resources" => dictionary! { "ExtGState" => dictionary! { "G" => dictionary! { "BM" => "Multiply" } } },
            "Group" => dictionary! { "S" => "Transparency" },
        },
        format!("/G gs 1 0.9 0.2 rg {} {} {} {} re f", r[0], r[1], r[2] - r[0], r[3] - r[1]).into_bytes(),
    ));
    new.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Highlight", "Rect" => rect, "P" => page, "F" => 4,
        "QuadPoints" => vec![r[0].into(), r[3].into(), r[2].into(), r[3].into(), r[0].into(), r[1].into(), r[2].into(), r[1].into()],
        "C" => vec![1.into(), 0.9.into(), 0.2.into()], "Contents" => Object::string_literal("turboPDF prova C"),
        "AP" => dictionary! { "N" => ap },
    })
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let bytes = std::fs::read(&a[1])?;
    let size = bytes.len();
    let t = Instant::now();
    let doc = Document::load_mem(&bytes)?;
    let load = t.elapsed();
    if let Some(p @ 1..=2) = certification(&doc) {
        bail!("RIFIUTATO: certificazione DocMDP livello {p}, annotazioni non ammesse");
    }
    let page = doc.page_iter().next().expect("pagina");
    let annots = doc.get_dictionary(page)?.get(b"Annots").ok().cloned();
    let t = Instant::now();
    let mut inc = IncrementalDocument::create_from(bytes, doc);
    let id = highlight(&mut inc.new_document, page, [72.0, 600.0, 320.0, 630.0]);
    match annots {
        Some(Object::Reference(list)) => {
            inc.opt_clone_object_to_new_document(list)?;
            inc.new_document.get_object_mut(list)?.as_array_mut()?.push(id.into());
        }
        other => {
            let mut list = other.and_then(|o| o.as_array().ok().cloned()).unwrap_or_default();
            list.push(id.into());
            inc.opt_clone_object_to_new_document(page)?;
            inc.new_document.get_object_mut(page)?.as_dict_mut()?.set("Annots", list);
        }
    }
    if a.get(3).is_some() {
        let mut full = inc.get_prev_documents().clone();
        full.objects.extend(inc.new_document.objects.clone());
        full.max_id = inc.new_document.max_id;
        full.save(&a[2])?;
    } else {
        inc.save(&a[2])?;
    }
    let out = std::fs::metadata(&a[2])?.len();
    println!("caricamento={load:?} modifica+salvataggio={:?} ingresso={size} aggiunti={} memoria={}MB", t.elapsed(), out as i64 - size as i64, turbopdf_spike_ipc::private_bytes(std::process::id()) >> 20);
    Ok(())
}
