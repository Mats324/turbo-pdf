# Architettura

Il perché delle scelte è in [PROGETTO.md](PROGETTO.md). Qui c'è la mappa del codice.

```mermaid
flowchart LR
  app[turbopdf-app<br/>finestra] --> batch[turbopdf-batch<br/>operazioni]
  cli[turbopdf-cli<br/>riga di comando] --> batch
  app --> ai[turbopdf-ai<br/>assistente, rete]
  app --> win[turbopdf-win<br/>Windows]
  batch --> cos[turbopdf-cos<br/>scrive i PDF]
  batch --> convert[turbopdf-convert<br/>formati]
  batch --> ocr[turbopdf-ocr]
  app --> sign[turbopdf-sign<br/>firme]
  batch --> render[turbopdf-render<br/>code e cache]
  render -. memoria condivisa .-> worker[turbopdf-worker x N<br/>PDFium isolato]
```

| Crate | Compito | Non fa |
|---|---|---|
| `core` | Tipi comuni, preferenze, sessione, scritture sicure | Interfaccia, Windows |
| `cos` | Unico a scrivere PDF: modifica, annulla, salva, censura, moduli, struttura PDF/UA | Disegno |
| `render` | Code con priorità, riavvio dei processi caduti | Tipi dell'interfaccia |
| `worker` | Processo isolato con PDFium | Disco, rete |
| `ipc` | Messaggi e memoria condivisa | Logica |
| `convert` | Word, Excel, PowerPoint, EPUB, HTML, Markdown | Interfaccia |
| `ocr` | Riconoscimento con il motore di Windows | Interfaccia |
| `sign` | Firme PAdES e verifica | Chiavi private: restano a Windows |
| `batch` | Operazioni intere, uguali per finestra e riga di comando | Interfaccia |
| `win` | Stampa, installazione, credenziali, voce, ortografia | Logica PDF |
| `ai` | Assistente facoltativo | Leggere file, salvare chiavi |
| `cli` | Stesse operazioni da riga di comando | Logica propria |
| `app` | Finestra, comandi, sessione | Lettura di PDF, attese |

## Dentro `app`

| File | Contiene |
|---|---|
| `main.rs`, `start.rs` | Avvio, argomenti, copia unica |
| `workspace.rs` | Documenti aperti, comandi, chiusura |
| `tabs.rs`, `board.rs`, `dock.rs`, `windows.rs`, `spaces.rs` | Schede, aree, pannelli, finestre, ambienti ([FINESTRE.md](FINESTRE.md)) |
| `resume.rs`, `recover.rs` | Sessione e copie di recupero ([AFFIDABILITA.md](AFFIDABILITA.md)) |
| `doc.rs`, `engine.rs` | Vista del documento e thread di modifica |
| `write.rs` | Scrittura diretta sulla pagina e barrette accanto alla selezione |
| `shell.rs`, `inspect.rs`, `home.rs`, `custom.rs`, `report.rs` | Parti della finestra |
| `bar.rs`, `commands.rs`, `tools.rs`, `ops.rs` | Aree, comandi, strumenti, operazioni |

## Regole che non cambiano

1. Il thread dell'interfaccia non aspetta mai.
2. Solo `turbopdf-cos` scrive PDF; l'originale resta intatto finché il nuovo file non è verificato.
3. Nessuna dipendenza GPL o AGPL collegata.
4. Nessuna rete senza un'azione esplicita.
5. Nessun numero di prestazioni senza una misura.

## Percorso di una modifica

Un comando chiama `Doc::apply`. Il lavoro va al thread di modifica di quel documento, dentro una transazione annullabile (`Editor::run`). Torna uno `Snapshot` con ciò che la vista deve sapere e un piccolo PDF con le sole pagine cambiate, che i worker disegnano.

## Terze parti

- `vendor/gpui-component`: copia della versione 1.2.0 con una riga cambiata, spiegata in `VENDORED.md`.
- `third_party/pdfium`: PDFium con versione e licenze.
- Fork `rf-gpui`, a revisione fissa in `Cargo.toml`.
