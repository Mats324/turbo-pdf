---
name: turbopdf-render-pipeline
description: Pipeline di rendering di turboPDF - tasselli, cache, zoom, scorrimento, worker PDFium, memoria condivisa, miniature, selezione del testo. Usare quando si lavora su visualizzazione, fluidità, scatti, consumo di RAM/GPU, tempi di apertura, zoom sfocato, pagine bianche, o si profila l'app, anche se l'utente dice solo "è lento" o "scatta".
---

# Pipeline di rendering

## Flusso

`viewport → tasselli richiesti → coda con priorità → worker → memoria condivisa → RenderImage → GPU`

- **Scorrimento**: si trasla ciò che è già in cache. Nessun rendering dentro `render()` o `paint()`.
- **Zoom**: si scala subito l'immagine disponibile e si chiede la nitida quando lo zoom è fermo (circa 100 ms). I livelli di zoom dei tasselli sono discreti, così la cache resta utile.
- **Tasselli**: circa 512×512 px fisici, chiave `(documento, revisione pagina, livello zoom, x, y, tema)`. Una pagina piccola è un tassello solo. Le pagine tecniche A0 sono il motivo per cui non si disegna la pagina intera.
- **Revisione pagina**: aumenta a ogni modifica della pagina. Invalida la cache senza doverla cercare.
- **Tutto ciò che deriva dalla pagina** (testo, ricerca, collegamenti, riquadri) va rifatto quando cambia la revisione, per le sole pagine cambiate. Dopo l'OCR una ricerca che resta su "nessun risultato" sembra un OCR fallito.
- **Dopo un salvataggio** le pagine sono le stesse immagini a un altro indirizzo: rimappare le chiavi, non ricaricare. Dimenticarlo mostra il documento di prima.
- **Campi dei moduli**: `FPDF_ANNOT` non li disegna. Servono l'ambiente dei moduli e `FPDF_FFLDraw`; nell'anteprima di una pagina modificata i widget diventano timbri.

## Priorità

1. Tasselli visibili, dal centro verso i bordi
2. Tasselli nella direzione dello scorrimento
3. Precaricamento vicino
4. Miniature di tutto il documento, a riposo

Ogni richiesta porta una generazione. Il worker scarta quelle superate prima di iniziare; una richiesta già in corso termina, quindi i tasselli devono restare piccoli. Durante uno scorrimento veloce si chiede solo la bassa risoluzione.

Le miniature (scala 0,15) si preparano tutte appena c'è tempo e non si scartano: nei salti lunghi sono l'unica cosa che evita la pagina bianca. Con documenti enormi si limita il loro totale in byte.

## Memoria

- 512×512 BGRA = 1 MiB. Una finestra 4K ne contiene circa 40: il bilancio si fa in byte, mai in numero di pagine.
- Due LRU separate, CPU e GPU, con limite legato alla RAM disponibile.
- GPUI conserva le texture: quando un `RenderImage` esce dalla cache va liberato con `drop_image`, altrimenti la memoria video cresce per sempre.
- Il worker limita le pagine aperte in byte, non in numero: con immagini grandi otto pagine aperte valgono centinaia di MB.
- Una finestra ridotta a icona libera i tasselli GPU dopo qualche secondo.

## Apertura

1. La finestra appare subito, con la dimensione della prima pagina.
2. Le dimensioni delle altre pagine si leggono a blocchi; fino ad allora si assume quella della prima. Quando arrivano, si mantiene ferma la pagina sotto gli occhi correggendo lo scorrimento.
3. Testo, segnalibri e indice di ricerca arrivano dopo, in secondo piano.

## Testo

Il worker restituisce i caratteri con i loro riquadri in coordinate pagina. Selezione, evidenziazione e ricerca si calcolano nell'app su questi dati, senza tornare al worker a ogni movimento del mouse. Le trasformazioni pagina/schermo stanno solo in `turbopdf-core::geometry` (origine PDF in basso a sinistra, rotazione, CropBox): duplicarle è la fonte classica di evidenziazioni spostate.

Gli oggetti dentro un Form XObject hanno misure nello spazio del modulo: comporre le matrici scendendo, altrimenti immagini e linee finiscono altrove.

## PDFium o hayro

PDFium è il motore principale: più completo (moduli, annotazioni, testo). `hayro` (Rust puro, sola lettura) è il candidato alternativo; i suoi autori segnalano ancora timeout e OOM su input ostili, quindi resta anch'esso nel worker. Il trait `PageRenderer` permette di confrontarli sullo stesso corpus.

## Diagnosi di uno scatto

1. Misurare prima di toccare, sempre in release. Per il lavoro del thread UI usare i cicli di CPU (`QueryThreadCycleTime`): `GPUI_FRAME_LOG` comprende l'attesa del vsync e fa sembrare lento ciò che non lo è.
   - Confrontare con una corsa a vuoto: dà il rumore del PC.
   - GPUI limita a circa 30 fps le finestre non attive e non disegna quelle ridotte a icona. È giusto nel prodotto; nelle misure disattivare il limite (`inactive_frame_interval: None`) e registrare se la finestra è visibile.
2. Se il thread UI supera il budget: cercare allocazioni, clonazioni, lock, layout di elementi fuori vista.
3. Se il thread UI è libero ma le pagine arrivano tardi: guardare priorità, richieste superate, dimensione dei tasselli.
4. Se peggiora col tempo: texture non liberate o cache senza limite.
5. Sui portatili con due GPU verificare quale disegna: la copia fra schede costa a ogni fotogramma.

Un tetto alle texture caricate per fotogramma è stato provato e peggiora: non riproporlo senza dati nuovi.

Correggere la causa trovata e riportare i numeri prima e dopo.

## Dopo ogni problema

Quando un errore, un test fallito o una review porta a una correzione, il lavoro non è finito finché non si è controllato se questa skill poteva evitarlo.

1. Trovare la causa, non solo il sintomo.
2. Chiedersi quale skill `turbopdf-*` avrebbe dovuto dirlo. Se una regola mancava, era sbagliata o poco chiara, correggerla lì.
3. Scrivere la regola generale e il suo perché, non il racconto del singolo caso. Modificare o togliere una regola esistente è meglio che aggiungerne una simile.
4. Non toccare le skill esterne, copiate a revisione fissa: la correzione va nella skill `turbopdf-*` più vicina, che prevale.
5. Annotare la modifica in `docs/LEZIONI.md` (data, problema, causa, skill aggiornata) e dirla all'utente. Se nessuna skill andava cambiata, dire anche questo.
