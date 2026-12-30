//! turboPDF da riga di comando: le stesse operazioni dell'app.
mod args;
mod extras;
mod read;
mod tools;

use anyhow::{Result, bail};
use args::Args;

fn main() {
    // chi legge può smettere prima («| head»): non è un errore da raccontare
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| {
        if i.payload().downcast_ref::<String>().is_some_and(|s| s.starts_with("failed printing to stdout")) { std::process::exit(0) }
        usual(i)
    }));
    if let Err(e) = run() {
        eprintln!("errore: {e:#}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let mut a = Args::new(std::env::args().skip(1));
    let Some(cmd) = a.next() else {
        print!("{}", HELP);
        return Ok(());
    };
    match cmd.as_str() {
        "info" => read::info(a),
        "testo" => read::text(a),
        "cerca" => read::find(a),
        "disegna" => read::render(a),
        "commenti" => read::comments(a),
        "commenta" => read::annotate(a),
        "stampa" => read::print(a),
        "unisci" => tools::merge(a),
        "dividi" => tools::split(a),
        "estrai" => tools::extract(a),
        "pagine" => tools::pages(a),
        "comprimi" | "proteggi" | "sproteggi" | "filigrana" | "righe" | "appiattisci" | "pulisci" | "censura" | "togli-vuote" | "ocr" | "pdfa" | "esporta" | "crea" | "sequenza" => tools::batch(&cmd, a),
        "campi" => tools::fields(a),
        "compila" => tools::fill(a),
        "paragrafi" => tools::blocks(a),
        "riscrivi" => tools::rewrite(a),
        "confronta" => tools::compare(a),
        "certificati" => tools::certs(a),
        "firma" => tools::sign(a),
        "verifica" => tools::verify(a),
        "trova-campi" => tools::detect(a),
        "lingue" => tools::languages(a),
        "indice" => extras::outline(a),
        "proprieta" => extras::properties(a),
        "allegati" => extras::attachments(a),
        "livelli" => extras::layers(a),
        "accessibilita" => extras::accessibility(a),
        "sostituisci" => extras::replace(a),
        "struttura" => extras::structure(a),
        "figure" => extras::figures(a),
        "ascolta" => extras::heard(a),
        "aiuto" | "--help" | "-h" => {
            print!("{}", HELP);
            Ok(())
        }
        c => bail!("comando sconosciuto: {c}. Usa «turbopdf-cli aiuto»"),
    }
}

const HELP: &str = include_str!("aiuto.txt");
