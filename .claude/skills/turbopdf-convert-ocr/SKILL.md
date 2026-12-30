---
name: turbopdf-convert-ocr
description: Conversione e OCR in turboPDF - PDF verso Word, Excel, PowerPoint, HTML, Markdown, EPUB, immagini, PDF/A e viceversa, scansione, riconoscimento testo, tabelle, creazione PDF ed elaborazione batch. Usare quando si aggiunge o corregge un formato, un motore OCR, il riconoscimento di layout/tabelle o una coda batch.
---

# Conversione e OCR

## Modello intermedio

Ogni lettore produce `LayoutDoc`, ogni scrittore lo consuma: un formato nuovo costa un lettore o uno scrittore, non una coppia per ogni combinazione.

`LayoutDoc` tiene insieme due livelli: struttura (titoli, paragrafi, elenchi, tabelle, immagini) e geometria (riquadri, font, colori). Gli scrittori fluidi (Markdown, EPUB, HTML) usano la prima, quelli fissi (PPTX, DOCX "layout esatto") anche la seconda.

Ogni conversione restituisce anche `notes`: cosa è andato perso, in parole semplici ("3 formule esportate come immagini"). Mostrarle sempre. È ciò che distingue uno strumento affidabile da uno che nasconde i difetti.

## Da PDF

1. Usare i tag strutturali se il PDF li ha.
2. Altrimenti: colonne, ordine di lettura, poi titoli per dimensione relativa, elenchi, tabelle.
3. Tabelle: prima le linee vettoriali, poi l'allineamento degli spazi. Nel dubbio esportare testo, non una tabella inventata.
4. Pagina senza testo ma con immagine: proporre l'OCR.
5. Disegni vettoriali: non hanno un equivalente nei formati d'ufficio. Un gruppo di tracciati curvi diventa una sola immagine con le sue scritte; esportarne i pezzi riempie il documento di frammenti.
6. Righe tutte a spaziatura fissa: è un listato, non una tabella, e gli spazi contano.
7. Scritte verticali, apici e accenti scritti come segno a sé (`¨ı`) vanno ricomposti prima di cercare righe e paragrafi.

I PDF di prova devono comprendere due colonne con figure vettoriali e codice: sono i casi che un modulo o una lettera non mostrano. Aprire il risultato con il vero Word e guardarlo accanto all'originale.

| Destinazione | Strada |
|---|---|
| DOCX, PPTX, EPUB | Scrittori nostri, XML diretto |
| XLSX, CSV | `rust_xlsxwriter`; numeri come numeri, rispettando separatori italiani e inglesi |
| MD, HTML, TXT, EPUB | Scrittori propri da `LayoutDoc` |
| Immagini | Worker, con DPI scelto e a strisce per pagine grandi |
| PDF/A | `turbopdf_cos::pdfa` converte il file esistente. Punti che sfuggono: `Interpolate`, metadati dentro immagini e moduli, firme precedenti, font non incorporati, CMYK senza profilo. Se manca qualcosa di irrecuperabile si rifiuta dicendo perché. Riuscita solo se veraPDF la conferma |

## Verso PDF

| Origine | Strada |
|---|---|
| Immagini | JPEG incorporato senza ricodifica, le altre senza perdita |
| MD, TXT, HTML semplice | Impaginazione nostra (`compose.rs` con `Typeset` di `turbopdf-cos`) |
| DOCX, XLSX, PPTX | 1. Microsoft Office installato (automazione COM). 2. LibreOffice installato. 3. Impaginazione semplificata nostra, con avviso esplicito |

Un'impaginazione fedele di Office scritta da zero vale anni di lavoro: non prometterla. Non installare LibreOffice di nascosto. Con COM: istanza separata, macro disattivate, timeout, chiusura solo del processo avviato da noi.

## OCR

Trait `OcrEngine { languages, recognize(image, lang) -> parole con riquadro e confidenza }`:

- **Windows.Media.Ocr**: predefinito. Già nel sistema, offline; solo lingue installate in Windows.
- **oar-ocr** (PP-OCR via ONNX Runtime), non ancora integrato: qualità alta, tabelle e layout. I modelli sono un download separato: chiedere, mostrare dimensione, controllare lo SHA-256.

Passi: rendering a 300 DPI, raddrizzamento, pulizia, riconoscimento, scrittura. Il testo invisibile (`Tr 3`) va allineato parola per parola sopra l'immagine originale, che non viene ricompressa. Saltare le pagine che hanno già testo, salvo richiesta. La modalità "modificabile" è diversa: ricostruisce la pagina, quindi salva una copia.

## Batch

Una coda unica in `turbopdf-core`: ogni file è indipendente, un errore non ferma gli altri, il riepilogo elenca i falliti con il motivo. Mai sovrascrivere l'origine senza scelta esplicita. Il numero di lavori paralleli dipende dalla RAM. L'interfaccia ha la precedenza: i lavori batch girano a priorità bassa.

## Misure e parole

- Il corpo dichiarato può valere 1 con la scala nella matrice: allora conta l'altezza vista. Solo in quel caso: radici e parentesi grandi sono alte senza essere titoli.
- Le parole spezzate a fine riga portano `-`, U+0002, U+00AD o U+FFFE: normalizzarle prima di cercarle in un dizionario.
- Una correzione all'impaginazione si prova su almeno due documenti di origine diversa, confrontando la struttura prima e dopo.

## Dopo ogni problema

Quando un errore, un test fallito o una review porta a una correzione, il lavoro non è finito finché non si è controllato se questa skill poteva evitarlo.

1. Trovare la causa, non solo il sintomo.
2. Chiedersi quale skill `turbopdf-*` avrebbe dovuto dirlo. Se una regola mancava, era sbagliata o poco chiara, correggerla lì.
3. Scrivere la regola generale e il suo perché, non il racconto del singolo caso. Modificare o togliere una regola esistente è meglio che aggiungerne una simile.
4. Non toccare le skill esterne, copiate a revisione fissa: la correzione va nella skill `turbopdf-*` più vicina, che prevale.
5. Annotare la modifica in `docs/LEZIONI.md` (data, problema, causa, skill aggiornata) e dirla all'utente. Se nessuna skill andava cambiata, dire anche questo.
