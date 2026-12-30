# turboPDF: progetto

Stato al 28 dicembre 2026. Le versioni citate sono state controllate in questa data. Le fasi 0–5 sono concluse: numeri e limiti in `FASE-0.md` e `FASI-1-5.md`.

## 1. Obiettivo

Un programma PDF nativo per Windows 11 che copra ciò che fa Wondershare PDFelement 13, ma più rapido, leggibile e rispettoso dei file. Nelle recensioni PDFelement riceve spesso queste critiche: lentezza e blocchi con file grandi, licenze confuse, testo e font incoerenti dopo la modifica. Sono i tre punti su cui batterlo.

"Superiore" qui significa, in ordine:

1. Non si blocca mai, neanche con file enormi o danneggiati.
2. Non rovina i documenti e dice sempre cosa non ha potuto conservare.
3. Funziona offline, senza account.
4. Copre le funzioni usate davvero, poi le altre.

La parità completa è un lavoro lungo. Le fasi 0–2 danno già un programma utile ogni giorno.

## 2. Cosa si prende da rustyfiles

`gelenmedya/rustyfiles` (MIT) è un file manager in Rust e GPUI, circa 640.000 righe.

| Idea | Uso in turboPDF |
|---|---|
| Niente aspetta sul thread dell'interfaccia | Regola fondamentale |
| Pagine alle proporzioni vere subito, disegnate quando servono | Apertura dei documenti |
| Interfaccia separata dalla logica e da Windows | Suddivisione in crate |
| Vetro con ripiego automatico su altri materiali | `rf-glass` come dipendenza opzionale |
| Convertitore con un modello unico e note su cosa si perde | `LayoutDoc` e `notes` |
| Componenti aggiuntivi come processi separati | turboPDF potrà diventare un add-on di rustyfiles |

Il suo visualizzatore PDF usa il motore di Windows, adatto a un'anteprima ma non a un editor.

## 3. Scelte tecniche

| Parte | Scelta | Perché | Alternativa scartata |
|---|---|---|---|
| Linguaggio | Rust | Velocità da C++, memoria sicura su file ostili, stessa base di rustyfiles | C++: pari velocità, più rischi |
| Interfaccia | GPUI 0.3 con gpui-kit 1.2 | Disegno su GPU, oltre 60 componenti, liste virtuali | Tauri: passa da un browser. Slint: licenza GPL, royalty-free o commerciale |
| Rendering | PDFium in processi separati | Completo e maturo, licenza permissiva | MuPDF: AGPL |
| Scrittura | lopdf 0.48 dentro `turbopdf-cos` | Accesso a ogni oggetto, salvataggio incrementale | Salvataggio di PDFium: riscrive tutto |
| Creazione | Impaginazione nostra sopra `turbopdf-cos` | Stessi font e stesso codice della modifica del testo | krilla: un secondo modo di scrivere PDF |
| Controllo file | qpdf (Apache-2.0) | Secondo lettore indipendente | — |
| OCR | Windows.Media.Ocr; oar-ocr rimandato | Subito e offline | Tesseract: non installato, da distribuire |
| IA opzionale | SDK ufficiale `anthropic` in `turbopdf-ai`, chiave dell'utente | Un solo crate usa la rete; spento finché non lo si accende | — |
| Office verso PDF | Office o LibreOffice se presenti | Unica via fedele | Motore proprio: anni di lavoro |

**Perché processi e non thread.** PDFium non è thread-safe e il suo wrapper Rust mette in fila tutte le chiamate. Più processi danno parallelismo reale e, se un PDF fa cadere il motore, l'app resta in piedi.

```
turbopdf-app (GPUI) ── turbopdf-core (documento, operazioni, undo)
   │                      ├── turbopdf-cos      scrive i PDF
   │                      ├── turbopdf-convert  formati
   │                      ├── turbopdf-ocr      testo dalle immagini
   │                      └── turbopdf-sign     firme
   ├── turbopdf-ai       assistente facoltativo, unico a usare la rete
   └── turbopdf-render ──memoria condivisa── turbopdf-worker × N (PDFium, isolati)
```

## 4. Interfaccia

Direzione «Studio», scelta il 28 dicembre 2026 fra tre proposte (`docs/grafica/modello.html`): colonna delle aree a sinistra, comandi con nome in alto, proprietà a destra, Home che parte dalle azioni. Sostituisce l'isola fluttuante, giudicata troppo spoglia e poco accessibile.

Cinque principi: immediatezza, efficienza, chiarezza, accessibilità universale, piacevolezza. Regole pratiche nella skill `turbopdf-glass-ui`.

Aspetto a scelta, al primo avvio e in ogni momento: pieno (predefinito), Mica, vetro. Con il vetro la finestra rifrange il desktop (`rf-glass`, richiede il fork `rf-gpui`) e i pannelli sfocano le pagine che ci passano sotto. Il vetro non deve mai costare fluidità o leggibilità.

## 5. Funzioni e fasi

Riferimento: pagine ufficiali di PDFelement 13 (specifiche, novità, guida).

| Area | Funzioni | Fase |
|---|---|---|
| Lettura | Schede, miniature, segnalibri, ricerca, zoom, vista doppia, modalità notte, presentazione, stampa | 1 |
| Commenti | Evidenzia, sottolinea, note, forme, penna, timbri, misure, elenco e riepilogo | 1 |
| Pagine | Unisci, dividi, estrai, ruota, riordina, ritaglia, ridimensiona, elimina vuote | 2 |
| Sicurezza | Password AES-256, permessi, censura verificata, pulizia metadati | 2 |
| Compressione | Immagini, font, oggetti inutili, con anteprima del risultato | 2 |
| Elementi di pagina | Filigrana, sfondo, intestazioni, numeri, Bates, link | 2 |
| Creazione | Da immagini, testo, Markdown, HTML, appunti, scanner, Office | 2–3 |
| Moduli | Compilazione (2), creazione e riconoscimento campi, import/export dati | 2–4 |
| Modifica | Immagini e oggetti (3), testo per riga e paragrafo, ortografia | 3 |
| OCR | Ricercabile (3), modificabile, per area, tabelle | 3–4 |
| Conversione | Immagini, TXT, MD, HTML (3), DOCX, XLSX, PPTX, EPUB, PDF/A (4) | 3–4 |
| Firme | Immagine (1), certificato PAdES, verifica, marca temporale | 4 |
| Confronto | Testo e aspetto, affiancato | 4 |
| Batch | Coda unica per tutte le operazioni, riga di comando | 2 in poi |
| Windows | «Apri con», tasto destro, «Invia a», una sola finestra, installazione per utente | 5 |
| IA opzionale | Domande sul documento, riassunto, traduzione | 5 |

Rimandate senza data: anteprima in Esplora file, stampante virtuale (richiede un driver firmato; c'è già «Microsoft Print to PDF»), scanner, ortografia, oar-ocr, HWP, moduli XFA dinamici, audio e video, raccolta firme online, cloud proprio, podcast e quiz generati.

In più rispetto a PDFelement: riga di comando per ogni operazione, note su ciò che una conversione perde, controllo automatico della censura, nessuna telemetria.

## 6. Roadmap

Ogni fase finisce con un programma avviabile e una verifica.

**Fase 0 – Prove di fattibilità. Conclusa.** Rispondevano ai dubbi che potevano cambiare il progetto.
- A. GPUI, gpui-kit e fork `rf-gpui` insieme: compila? Il vetro si vede?
- B. PDFium in un worker con memoria condivisa: 1000 pagine scorrono entro il budget?
- C. lopdf: salvataggio incrementale di un file firmato, firma ancora valida?
- D. Cambiare una parola in cinque PDF reali con font a sottoinsieme.

*Esito*: scelte confermate. Restano memoria da ridurre, riga da reimpaginare nella modifica del testo, firme da controllare in Acrobat.

**Fase 1 – Lettore. Conclusa.** Tutto ciò che serve per usarlo al posto del lettore attuale, con commenti e firma a immagine.

**Fase 2 – Strumenti sulle pagine. Conclusa.** Unione, divisione, sicurezza, censura, compressione, moduli, batch, riga di comando.

**Fase 3 – Modifica e OCR. Conclusa.** Testo, immagini, OCR ricercabile, prime esportazioni.

**Fase 4 – Ufficio. Conclusa.** Conversioni Office, PDF/A, firme digitali, confronto, creazione moduli.

**Fase 5 – Integrazione. Conclusa.** Windows, IA opzionale, installazione. L'add-on per rustyfiles è pronto nel programma; pubblicarlo richiede un repository pubblico; la licenza è Apache-2.0 (`packaging/rustyfiles/`).

## 7. Rischi

| Rischio | Contromisura |
|---|---|
| Ogni aggiornamento può rompere l'accordo fra `rf-gpui` e gpui-kit | Oggi funziona con una riga corretta. Ripiego: Mica e vetro interno senza fork |
| Modifica del testo su PDF irregolari | Modificare solo il blocco toccato; dire quando un font viene sostituito |
| PDF verso Word mai perfetto | Note esplicite, corpus di confronto, due modalità: fluida ed esatta |
| lopdf carica in memoria l'intero documento | Misurato: circa 1 GB di RAM per 500 MB. Si apre solo alla prima modifica, in secondo piano |
| GPUI cambia spesso | Versioni bloccate, aggiornamenti in un lavoro dedicato |
| Il percorso della cartella è lungo e contiene `{`, `]` e spazi | Confermato. Si lavora da `C:\turbopdf` e si compila in `C:\turbopdf-target` |

## 8. Ambiente di sviluppo

Requisiti e preparazione: `README.md`. Le misure pubblicate nei documenti vengono da un Ryzen 7 5700U con 16 GB, grafica integrata e RTX 3050, Windows 11.

## Fonti

- <https://github.com/gelenmedya/rustyfiles>, <https://github.com/gelenmedya/rf-gpui>
- <https://github.com/longbridge/gpui-kit>
- <https://github.com/ajrcarey/pdfium-render>, <https://github.com/bblanchon/pdfium-binaries>
- <https://github.com/J-F-Liu/lopdf>, <https://github.com/LaurenzV/hayro>, <https://github.com/GreatV/oar-ocr>
- <https://pdf.wondershare.com/tech-spec.html>, <https://pdf.wondershare.com/pdfelement/whats-new.html>
- <https://www.g2.com/products/wondershare-wondershare-pdfelement/reviews>, <https://www.capterra.com/p/148193/PDFelement-6/reviews/>
