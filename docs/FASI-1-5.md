# Fasi 1–5: esiti

> Fotografia alla fine della fase 5. Dopo sono cambiate l'interfaccia (direzione Studio, vedi `PROGETTO.md`) e diverse funzioni: lo stato aggiornato è in `CONFRONTO.md`.

28 dicembre 2026. Ryzen 7 5700U, 16 GB, Windows 11, Rust 1.101, PDFium 8230. PC in uso durante le prove. Documenti di prova pubblici: arXiv, NIST, FIPS, IRS, articolo TraceMonkey, scansione generata.

Programma da provare: `dist/turbopdf-0.1.1-x64/turboPDF.exe`. Archivio da distribuire: `dist/turbopdf-0.1.1-x64.zip` (29 MB). Non è firmato: Windows può mostrare un avviso.

## Cosa c'è

| Fase | Funzioni | Come è stato controllato |
|---|---|---|
| 1. Lettore | Schede, miniature, indice, ricerca, zoom, vista doppia, pagine scure, presentazione, stampa, commenti, timbri, misure, firma a immagine | Finestra vera; ricerca su 492 pagine in 2,8 s; stampa su «Microsoft Print to PDF»; commento su file firmato con firma ancora valida per pyHanko |
| 2. Pagine | Unisci, dividi, estrai, ordina, ruota, ritaglia, comprimi, password AES-256, censura, filigrana, numeri, Bates, moduli, lavori su molti file | Censura di una parola comune in quattro PDF: nessun residuo nel testo e nei flussi; lettere tolte uguali a quelle attese in due, 3 e 28 in più negli altri |
| 3. Modifica e OCR | Paragrafi con a capo automatico, immagini, OCR ricercabile o modificabile, esportazioni | Cinque PDF modificati e guardati; finestra vera: testo, immagini, annulla, OCR e ricerca del testo riconosciuto |
| 4. Ufficio | Word, Excel, PowerPoint, EPUB, HTML, Markdown nei due versi dove ha senso, PDF/A, firma con certificato, verifica, confronto, creazione e riconoscimento campi | File aperti dal vero Office; cinque PDF/A-2b su cinque approvati da veraPDF; firme valide per pyHanko e qpdf |
| 5. Integrazione | «Apri con», tasto destro, «Invia a», finestra unica, installazione e disinstallazione per utente, assistente facoltativo, aspetto di rustyfiles | Installazione completa in una cartella e in un ramo del registro di prova; assistente con un servizio finto locale e rifiuto di una chiave inventata dal servizio vero; `look.json` seguito mentre gira |

Test automatici: tutti superati, circa 70. Riga di comando con le stesse operazioni: `turbopdf-cli aiuto`.

## Misure

| Cosa | Risultato | Obiettivo |
|---|---|---|
| Finestra visibile, 10 avvii con 492 pagine | mediana 155 ms; il primo 1,6 s | < 300 ms |
| Memoria privata dopo 3 s, app e 4 processi | 227 MB | < 200 MB: **non raggiunto** |
| Compressione media di `arxiv.pdf` | da 2163 a 1379 KB | |

Fluidità sul programma vero (5 secondi di scorrimento veloce, 492 pagine, più misure con il PC più o meno occupato): pieno da 83 a 136 fotogrammi al secondo, vetro da 47 a 100. Comporre la finestra costa 0,7 ms: il resto è impaginazione, scheda grafica e carico del PC. Avvio mediano 188 ms, memoria 234 MB.

## Assistente

Spento. Per accenderlo servono una chiave Anthropic dell'utente e una conferma. A ogni domanda parte il testo delle pagine scelte, mai il file, il nome o il percorso. Modello `claude-opus-5-6`: Anthropic conserva le richieste per 30 giorni. Se un filtro del modello rifiuta, il servizio passa da solo a un altro modello Claude. **Nessuna risposta vera è stata provata**: manca una chiave.

## Cosa manca

- Anteprima in Esplora file, stampante virtuale (richiede un driver firmato), scanner, ortografia, moduli XFA dinamici.
- Secondo motore OCR. Quello di Windows riconosce solo le lingue installate: su questo PC l'italiano.
- Le sottolineature disegnate a parte non si spostano.
- Scritture complesse (arabo, indiane) nella modifica del testo.
- PDF/A rifiutato, con spiegazione, per CMYK senza profilo e font non incorporati irrecuperabili.
- PDF verso Word reimpagina: le colonne originali non restano.

## Cosa non è stato provato

- Adobe Acrobat: né firme né moduli.
- Marca temporale, token e smart card. Non sono stati usati i certificati personali presenti in Windows.
- Voci del tasto destro viste a schermo in Esplora file. L'installazione in un profilo vero è stata provata il 28 dicembre 2026.
- Windows 10, contrasto elevato, scala 200%, lettori di schermo.
- Dalla finestra: stampa, trascinamento per riordinare le pagine, firma con certificato fino in fondo (provati da riga di comando o nei test), rettangolo e altre forme.
- Fuzzing e tavole A0.

## Add-on di rustyfiles

Il programma rispetta le regole tecniche. Pubblicarlo richiede scelte dell'autore: repository pubblico (la licenza, Apache-2.0, c'è), prova del flusso di rilascio. Istruzioni in `packaging/rustyfiles/`.
