# turboPDF

Lettore, editor e convertitore PDF nativo per Windows, in Rust + GPUI. Stato: fasi 0–5 concluse; cosa funziona, cosa manca e cosa non è stato provato in `docs/FASI-1-5.md`. Codice in `crates/`; `spikes/` contiene solo prove della fase 0. In `tools/`: `guida.py` pilota la finestra, `imprevisti.py` la interrompe, `schede.py` prova schede e finestre, `fluido.py` e `memoria.py` misurano.

- Scelte, funzioni e roadmap: `docs/PROGETTO.md`
- Confronto con cinque strumenti professionali e priorità: `docs/CONFRONTO.md`
- Mappa del codice: `docs/ARCHITETTURA.md`; chiusure, copie e sessione: `docs/AFFIDABILITA.md`; schede, aree, pannelli, ambienti: `docs/FINESTRE.md`
- Skill del progetto e provenienza di quelle esterne: `docs/SKILLS.md`

## Quale skill leggere

| Lavoro | Skill |
|---|---|
| Nuovo crate, dipendenza, operazione | `turbopdf-architecture` |
| Visualizzazione, scatti, memoria | `turbopdf-render-pipeline` |
| Qualunque scrittura di PDF | `turbopdf-pdf-editing` |
| Formati, OCR, batch | `turbopdf-convert-ocr` |
| Tutto ciò che si vede | `turbopdf-glass-ui`, poi `interfacce-su-misura`, `gpui-kit-design-guides` e `gpui-kit` |
| Prima di dire "fatto" | `turbopdf-verify` |

Stesso prefisso, cose diverse: le skill sono solo quelle di questa tabella; `turbopdf-app`, `-core`, `-cos`, `-render`, `-worker`, `-ipc`, `-convert`, `-ocr`, `-sign`, `-win`, `-batch`, `-ai`, `-cli` sono crate Rust.

In caso di contrasto le skill `turbopdf-*` prevalgono su quelle generiche.

## Regole sempre valide

- Lavorare e compilare da `C:\turbopdf`, da PowerShell. `build.ps1 -Check -App`, poi `build.ps1 -Release -App`; test con `build.ps1 -Test -Fast -App`, prova della finestra con `build.ps1 -Fast -App` (mai per misurare); archivio con `pacchetto.ps1`.
- Il thread dell'interfaccia non aspetta mai.
- Solo `turbopdf-cos` scrive PDF; l'originale resta intatto finché il nuovo file non è verificato.
- Nessuna dipendenza AGPL o GPL collegata al programma.
- Nessun numero di prestazioni senza una misura.
- Niente rete senza un'azione esplicita dell'utente.
- Dopo ogni problema risolto o review: controllare se una skill `turbopdf-*` va aggiornata per evitarlo in futuro, farlo, e annotarlo in `docs/LEZIONI.md`. Procedura in fondo a ogni skill `turbopdf-*`.
