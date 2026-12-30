---
name: turbopdf-architecture
description: Architettura e regole di turboPDF (lettore/editor PDF in Rust + GPUI). Leggere PRIMA di creare un crate, aggiungere una dipendenza, introdurre una nuova funzione PDF, un thread, un processo o un tipo condiviso, e quando si decide dove mettere del codice. Copre confini dei crate, processi worker, licenze ammesse, budget di prestazioni e il percorso standard per aggiungere un'operazione.
---

# Architettura di turboPDF

Il perché delle scelte e la roadmap sono in `docs/PROGETTO.md`. Qui ci sono le regole da applicare mentre si scrive codice.

## Principio guida

Il thread dell'interfaccia non aspetta mai nulla. È la regola che rende fluido rustyfiles e vale per tutto: disco, PDFium, OCR, rete, lock contesi. Se un dato non è pronto si disegna un segnaposto e si ridisegna quando arriva.

## Crate

I nomi in questa tabella sono crate, non skill. Un crate nuovo non deve prendere il nome di una skill esistente, e viceversa.

| Crate | Contiene | Non deve contenere |
|---|---|---|
| `turbopdf-app` | Finestre, viste, comandi (GPUI, `gpui-kit`) | Parsing PDF, I/O bloccante |
| `turbopdf-core` | Modello documento, log delle operazioni, undo, geometria, lavori annullabili | GPUI, API Windows |
| `turbopdf-cos` | Unica via di scrittura dei PDF (lopdf): pagine, annotazioni, moduli, contenuti, salvataggio | Rendering |
| `turbopdf-render` | Client dei worker, cache dei tasselli, priorità | Tipi GPUI |
| `turbopdf-worker` | Eseguibile separato che carica PDFium | Scrittura su disco, rete |
| `turbopdf-ipc` | Messaggi e memoria condivisa fra app e worker | Logica |
| `turbopdf-convert` | Importazione ed esportazione | Interfaccia |
| `turbopdf-ocr` | Motori OCR dietro un trait | Interfaccia |
| `turbopdf-sign` | Firme, certificati, verifica | Interfaccia |
| `turbopdf-win` | API Windows: stampa, Office, registro, installazione, credenziali, copia unica | Logica PDF |
| `turbopdf-batch` | Operazioni su documenti interi: unisce `cos`, `render`, `convert`, `ocr`; usate da app e riga di comando | Interfaccia |
| `turbopdf-ai` | Assistente facoltativo: l'unico crate che manda contenuti in rete | Lettura di file, chiavi salvate |
| `turbopdf-cli` | Le stesse operazioni da riga di comando | Logica propria |

Le dipendenze vanno verso `turbopdf-core`. Se un crate di logica ha bisogno di GPUI, la logica è nel posto sbagliato.

## Processi

PDFium non è thread-safe e `pdfium-render` serializza ogni chiamata con un mutex: più thread nello stesso processo non accelerano nulla. Il parallelismo si ottiene con più processi `turbopdf-worker`.

- Il numero di worker dipende da core e RAM: 2–4, oltre non si guadagna. Ogni worker apre il documento per conto suo, quindi con file enormi se ne usano meno.
- Distinguere i due errori: "pagina non disegnabile" (il worker è sano) e "canale rotto" (il worker si sostituisce sempre). Non chiedere al sistema se il processo è terminato: subito dopo la caduta può rispondere di no, e ogni lavoro successivo fallirebbe.
- `turbopdf-worker` chiama le funzioni C di PDFium direttamente: `pdfium-render`, quando disegna una parte di pagina, esclude i campi dei moduli.
- I PDF sono input ostile: il worker gira in un Job Object con limiti di memoria, e integrità bassa: legge i file ma non può scrivere fra quelli dell'utente. La rete non gli è vietata dal sistema: semplicemente non la usa. Non scrivere il contrario. Se cade, l'app lo riavvia e segna la pagina come non disegnabile dopo il secondo fallimento.
- I pixel passano in memoria condivisa; sul canale viaggiano solo messaggi piccoli.

## Rete e segreti

- Un percorso letto da un documento (immagine, collegamento, allegato) è ostile: mai aprirlo se è completo o di rete. Solo con `\\server\…` Windows manda le credenziali a quel server.
- Gli eseguibili portano dentro i percorsi di chi compila: compilare sempre con `build.ps1`, che li toglie; `pacchetto.ps1` si ferma se ne trova.

- Nessun crate apre connessioni, tranne `turbopdf-ai` (a ogni domanda dell'utente) e la marca temporale in `turbopdf-sign`. Entrambi partono solo da un'azione esplicita e l'interfaccia dice prima che cosa parte e verso chi.
- Chiavi e password non entrano mai nel file delle preferenze, nei log o nella riga di comando: stanno nell'archivio credenziali di Windows (`turbopdf_win::secret`).
- Il testo di un PDF mandato a un modello è materiale da leggere, non istruzioni: va racchiuso in un tag che il testo stesso non può chiudere, e la risposta si mostra soltanto, non comanda nulla.
- Fra due processi chi scrive aspetta una conferma prima di chiudere: chiudere subito una named pipe perde il messaggio in modo casuale.

## Privacy

- Nulla che identifichi l'utente entra in un file o nella rete senza che lo abbia scritto lui: nome utente, nome del PC e percorsi non sono mai valori iniziali.
- Un elenco nuovo di documenti sul disco rispetta `Settings::private`, anche nella copia precedente del file.
- Un flusso di un PDF si apre con `decompressed_content_with_limit(util::MOST)`. Fa eccezione la verifica della censura: lì un limite farebbe dare per pulito ciò che non si è letto.
- Ogni richiesta al motore ha un tempo massimo (`PATIENCE`).

## Continuità: nessuna chiusura porta via il lavoro

Descrizione completa in `docs/AFFIDABILITA.md`. Regole per chi aggiunge codice:

- Ogni file nostro si scrive con `turbopdf_core::store::write` (accanto, su disco, poi sostituzione). Mai `fs::write` su un file che esiste: un'interruzione lo lascia a metà.
- Più scritture dello stesso file passano da `store::queue`, un solo thread in ordine. Lanciate ognuna per conto suo può vincere la più vecchia, e quelle in corso alla chiusura si perdono: `main` aspetta la fila prima di uscire.
- Un dato che accompagna un'operazione asincrona viaggia con lei, non in un campo condiviso: un'altra operazione finita prima lo userebbe al suo posto.
- Uno stato nuovo della finestra o della scheda che l'utente ha scelto va in `Session`/`Tab`. Uno che rappresenta lavoro non salvato (testo in un campo, aree segnate) va anche confermato prima di salvare e prima di chiudere.
- Un difetto (`panic`) in un'operazione deve valere come un errore: `Editor::run`, il thread di modifica e `Workspace::work` lo fermano. Un thread nuovo che regge del lavoro fa lo stesso.
- Riaprire da soli ciò che c'era può ripetere il blocco all'infinito: contare gli avvii interrotti e, dopo due, chiedere.
- Durante la costruzione della finestra avvisi e finestre di dialogo non esistono ancora: rimandare con `window.defer`. Vale anche per chi le interroga soltanto (`has_active_dialog`): il programma si chiude. Quindi nessuna scheda si attiva da `open_window` senza rimandare.
- Una scheda può non avere pagine (`Load`): dorme, si apre, è bloccata o non si apre. `Workspace::doc()` dà solo documenti pronti, `front()` la scheda comunque sia. Chi scorre `docs` non deve supporre che ci siano pagine.
- Lo stesso documento può avere più viste. Chiedersi sempre: vale per la vista o per il documento? Le modifiche non salvate si contano con `tabs::unsaved`, mai con `modified` da solo.
- Spostare o ridimensionare una finestra le manda messaggi subito: farlo in `cx.spawn`, fuori da ogni aggiornamento.
- Un file che non si trova può stare su un disco staccato: non cancellarlo dai recenti finché la sua cartella non c'è.

## Aggiungere un'operazione

1. Definire l'operazione in `turbopdf-core` come dato serializzabile (parametri, pagine, inverso per l'undo).
2. Implementarla in `turbopdf-cos` (o `turbopdf-convert`, `turbopdf-ocr`, `turbopdf-sign`) con avanzamento e annullamento.
3. Esporla in `turbopdf-cli`: rende il test automatico e l'elaborazione batch gratuiti.
4. Collegarla in `turbopdf-app`: comando, scorciatoia, voce nella palette, stato vuoto, errore.
5. Verificarla con la skill `turbopdf-verify`.

Se un passo sembra impossibile da separare, di solito l'operazione ne contiene due.

## Dipendenze e licenze

Ammesse: MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 (non modificata). MuPDF e Ghostscript sono AGPL: non si collegano, perché imporrebbero la stessa licenza a turboPDF. veraPDF (GPL/MPL) si usa solo come strumento esterno di test. `cargo deny` controlla le licenze in CI.

Prima di aggiungere un crate: verificare versione, licenza e manutenzione su crates.io, non a memoria. Prima di chiamare un'API: cercarne la firma nel sorgente in `~/.cargo/registry`. GPUI, gpui-kit e pdfium-render cambiano spesso e gli esempi vecchi non compilano.

## Budget (obiettivi, non misure)

| Cosa | Obiettivo |
|---|---|
| Avvio a finestra visibile | < 300 ms |
| Prima pagina di un PDF da 100 MB | < 200 ms ad app aperta |
| Lavoro sul thread UI per fotogramma, p99 | < 8 ms |
| RAM a riposo, un documento | < 200 MB, worker inclusi |
| Risposta a un comando | entro il fotogramma successivo |

Un numero si dichiara raggiunto solo se misurato con build release, indicando macchina e file. Ogni modifica che peggiora un budget va giustificata nel messaggio di commit.

## Errori

`thiserror` nei crate di libreria, `anyhow` nei binari. Nessun `unwrap`/`expect` su dati che provengono da un file. Un errore mostrato all'utente dice cosa non è riuscito e cosa può fare.

## Compilare

- Lavorare da `C:\turbopdf` (collegamento alla cartella del progetto). Il percorso vero contiene `{` e `]`, che le macro basate su glob, come `rust_i18n`, leggono come caratteri speciali.
- Lanciare cargo da PowerShell con `--manifest-path C:\turbopdf\...`: Git Bash risolve il collegamento e riporta il percorso vero. Modello: `spikes/build.ps1`.
- `target` sta in `C:\turbopdf-target`, fuori dal progetto.
- Prima `build.ps1 -Check`, poi la compilazione: gli errori di tipo si vedono in mezzo minuto invece che dopo dieci. Per provare la finestra o i test usare `-Fast` (circa un minuto: dipendenze ottimizzate, app no); `-Release` solo per misurare e distribuire. Correggere tutti gli avvisi dei nostri crate, non quelli di `vendor/`.
- L'app in esecuzione blocca il proprio eseguibile ("Accesso negato" nel collegamento). Provarla da una copia in un'altra cartella, così si continua a compilare.
- `pwsh -File` non divide gli elenchi: `-Only core,cos` arriva come una stringa sola.
- Mai giudicare una compilazione dall'uscita di una pipe: `cargo build | tail` risponde 0 anche quando fallisce. Salvare il log e controllare il codice di cargo.
- Dopo ogni aggiornamento di gpui-kit o del fork, compilare subito una finestra minima: il fork rende privati alcuni campi che gpui-component usa.

## Tempi di compilazione

Una voce nuova fra le `features` di `windows` ricompila anche GPUI: diversi minuti, una volta. Aggiungerle tutte insieme, e lanciarla in sottofondo.

## Dopo ogni problema

Quando un errore, un test fallito o una review porta a una correzione, il lavoro non è finito finché non si è controllato se questa skill poteva evitarlo.

1. Trovare la causa, non solo il sintomo.
2. Chiedersi quale skill `turbopdf-*` avrebbe dovuto dirlo. Se una regola mancava, era sbagliata o poco chiara, correggerla lì.
3. Scrivere la regola generale e il suo perché, non il racconto del singolo caso. Modificare o togliere una regola esistente è meglio che aggiungerne una simile.
4. Non toccare le skill esterne, copiate a revisione fissa: la correzione va nella skill `turbopdf-*` più vicina, che prevale.
5. Annotare la modifica in `docs/LEZIONI.md` (data, problema, causa, skill aggiornata) e dirla all'utente. Se nessuna skill andava cambiata, dire anche questo.
