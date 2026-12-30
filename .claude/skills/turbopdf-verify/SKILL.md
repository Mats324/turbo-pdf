---
name: turbopdf-verify
description: Come verificare che una modifica a turboPDF funzioni davvero - corpus di PDF, confronto visivo, riapertura con un secondo motore, fuzzing, benchmark, prove sulla finestra vera, controlli di rilascio. Usare prima di dichiarare finita qualunque funzione o correzione, quando si scrivono test, e quando si preparano una release o dei numeri di prestazioni.
---

# Verifica

"Compila e i test passano" non significa "funziona". Riportare sempre cosa è stato provato e cosa no.

Per le tecniche generali: `rust-testing`; per pilotare la finestra: `windows-desktop-e2e`.

## Quali prove

Solo quelle che la modifica può aver rotto, scelto dall'utente il 29 dicembre 2026. Dire quali non si sono rifatte.

| Toccato | Prove |
|---|---|
| Un crate di logica | I suoi test: `build.ps1 -Test -Fast -Only 'core'` |
| Aspetto o disposizione | Una fotografia per caso cambiato e la prova di `schede.py` che lo riguarda |
| Disposizione, barre o pannelli di Commenta, Modifica e Personalizza | Anche le immagini del README, con `tools/immagini.py`: poi guardarle, i punti dove clicca dipendono dalla disposizione |
| Titolo, colonna, barra, pannelli, larghezze | `tools/adatta.py`, anche con testi a 200, e le sue fotografie |
| Un comando o una barra | `comandi.py` su quell'area sola; se cambia la posizione della pagina anche `testo`, che clicca a coordinate |
| Schede, sessione, trascinamento | Le prove di `schede.py` interessate |
| Apertura, salvataggio, chiusura, avvio | `imprevisti.py` |
| Lettura di PDF, worker | `ostili.py` |
| Scrittura di PDF | «Per ogni operazione che scrive un PDF» |

Tutta la serie solo prima di una versione pubblica, o se l'utente la chiede. Una prova fallita si ripete da sola, non con tutte le altre.

## Corpus

`tests/corpus/` contiene un `manifest.toml`: file, origine, licenza, SHA-256 e cosa dimostra. Coprire: PDF grande (1000+ pagine), tavola A0, scansione, ruotato, CropBox diverso da MediaBox, cifrato, firmato, modulo AcroForm, XFA, arabo e cinese, livelli, xref danneggiata, file troncato.

Mai aggiungere documenti personali dell'utente. Ogni bug corretto aggiunge un file minimo, generato se possibile.

## Per ogni operazione che scrive un PDF

1. **Riapertura** con PDFium e con un secondo lettore (`qpdf --check`). Un lettore solo tollera i propri errori.
2. **Confronto visivo**: le pagine non toccate sono identiche; quella toccata cambia solo nell'area prevista.
3. **Testo**: estrarre e confrontare. Copia e ricerca devono funzionare ancora.
4. **Undo** riporta allo stato iniziale; **redo** al finale.
5. **Interruzione**: annullando a metà, l'originale è intatto e non restano file temporanei.
6. **Firme**: un documento firmato resta valido, oppure l'utente è stato avvisato.

Per la censura si aggiunge la ricerca dei termini nei flussi decompressi del risultato.

Dopo i controlli automatici **guardare l'immagine prima/dopo**. Parole sovrapposte e font stonati superano estrazione del testo, confronto delle aree e `qpdf`.

Se un validatore dà un esito negativo inatteso, ripetere la prova con un file prodotto dal validatore stesso: distingue un nostro errore da un suo limite. pyHanko, per esempio, non riconosce le annotazioni come modifica ammessa ed è lentissimo oltre qualche centinaio di pagine: un processo per file, con limite di tempo.

## Robustezza

- `cargo-fuzz` su `turbopdf-cos` e `turbopdf-ipc`: l'app deve sopravvivere a qualunque risposta di un worker compromesso.
- Uccidere il worker durante il rendering: l'app continua e ridisegna. Verificare che il lavoro fosse davvero in corso (riavvii maggiori di zero) e che nessun tassello manchi.

- `tools/imprevisti.py` interrompe il programma vero in tredici modi (blocco, spegnimento di Windows, chiusura, preferenze rovinate, file spariti, salvataggio ucciso a metà...) e controlla file e sessione. Rifarla quando si toccano apertura, salvataggio, chiusura o avvio. Se una prova dà «MALE», guardare prima la foto: un clic fuori posto sembra un difetto.
- Provare anche il secondo avvio, non solo il primo: è lì che si riaprono schede, copie e avvisi.

- **Ogni comando visibile si preme.** `tools/comandi.py` prende i pulsanti dall'albero di accessibilità, chiede a Windows che cosa c'è in quel punto (`WM_NCHITTEST`) e poi clicca; fa lo stesso con le scorciatoie, usando i messaggi veri di Alt, e riscrive un paragrafo da cima a fondo. Un clic mandato alla finestra senza quella domanda dà per vivo un pulsante morto.
- `tools/schede.py` prova schede, aree, pannelli, finestre e ambienti; `tools/memoria.py` misura la memoria con molte schede, `tools/chiuse.py` se resta occupata dopo averle chiuse. Prima di correggere una perdita sospetta, misurarla: GPUI libera già da solo le immagini inutilizzate oltre 64 MB. Rifarle quando si toccano apertura, sessione o trascinamento.
- `tools/ostili.py` dà al motore file annidati, bombe, cicli e file alterati. Rifarla quando si tocca la lettura dei PDF o il worker.
- Una compilazione alla volta. Se l'utente sta usando il PC: `CARGO_BUILD_JOBS=4` e priorità bassa.
- Mai due prove di tastiera insieme: i tasti modificatori sono in comune per tutto Windows, e falliscono tutte senza che l'app abbia colpa.
- Uno strumento che avvia programmi li ferma anche se si interrompe (`atexit`), per numero.
- Provare con molti elementi, non solo con tre: trenta schede mostrano difetti che tre nascondono.
- Eseguire `tasti` da solo: la finestra di stampa di una prova blocca le altre.

## Prestazioni

- Solo build `--release`, alimentazione collegata, almeno 10 ripetizioni; riportare mediana e p99 con macchina e file.
- Un test di velocità fallito si ripete da solo prima di crederci. Non si allarga il limite per farlo passare.
- Confronti con altri programmi: stesso file, stessa macchina, metodo pubblicato. Senza misura non si scrive "più veloce di".

## Finestra vera

Per ogni modifica visibile avviare l'app con una configurazione separata (`TURBOPDF_CONFIG_DIR` su cartella vuota), eseguire il percorso dell'utente e fare uno screenshot. Mai provare sui documenti reali dell'utente.

- `tools/guida.py` manda clic e tasti alla finestra e la fotografa senza toccare mouse e fuoco dell'utente. Se la finestra è ridotta a icona la ripristina: una fotografia nera o minuscola significa questo, non un errore dell'app.
- Dopo un'azione controllare anche ciò che viene dopo: scorciatoie, ricerca, annulla, cambio scheda.
- Non usare mai i certificati personali che Windows elenca: per firmare serve un certificato di prova.
- Installazione, registro e credenziali si provano su un ramo e una cartella di prova, verificando che dopo la disinstallazione non resti nulla e che le voci di altri programmi ci siano ancora.

## Comandi abituali

Gli script Python di controllo impostano `sys.stdout.reconfigure(encoding="utf-8")`: la console di Windows usa cp1252 e si ferma su lettere come `ż`, facendo sembrare fallita una prova riuscita.

Le parti indipendenti vanno lanciate insieme; Cargo serializza le compilazioni, quindi compilare una volta e poi eseguire in parallelo.

```
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Rilascio

Una versione pubblicata non si può più cambiare: prima avviare a mano `release.yml` sulla repository (costruisce e prova, non pubblica), scaricare l'archivio che ne esce e provare quello, non quello locale. Poi `pubblica.ps1` e l'etichetta `vX.Y.Z` sulla repository, con `gh api`: `git push` è bloccato apposta. Cronologia e rami diversi da `main` restano sul PC, perché una repository pubblica non ha rami privati. Le note vengono da `CHANGELOG.md` e `packaging/VERSIONE.md`, mai dall'elenco dei commit.

`pacchetto.ps1` prepara l'archivio, raccoglie le licenze e si ferma se una dipendenza è solo GPL o AGPL.

Test verdi, budget misurati, licenze di PDFium e modelli incluse, installazione e disinstallazione provate su un profilo pulito, eseguibili firmati. Pubblicare è sempre una decisione dell'utente.

## Accessibilità

Programma e documenti sono due verifiche distinte. Programma: contrasto con `interfacce-su-misura/scripts/contrasto.py`, tastiera, 200%, alto contrasto. Documenti: veraPDF e ordine di lettura con `ascolta`. Nessuna delle due sostituisce un lettore di schermo vero.

La cartella temporanea si svuota da sola: ciò che serve a ripetere una prova va in `tools`.

## Finestra e fluidità

- Prima di avviare o fermare una copia di prova controllare se l'utente ha turboPDF aperto. Fermare solo il processo avviato da noi, per numero; pilotarlo con `guida.py pid:<numero>`.
- `tools/fluido.py` misura i fotogrammi sul programma vero, compilato con `-Release`, per ogni aspetto. Rifarla quando cambia il disegno della finestra. Riferimento del 28 dicembre 2026, 492 pagine: pieno 83-136 al secondo, vetro 47-100 secondo il carico del PC; composizione 0,7 ms. Misurare più volte e guardare la composizione prima di dare la colpa al codice.
- La voce si prova con `TURBOPDF_MUTO=1`: niente suoni sul PC di chi lavora.
- Nei confronti con altri programmi separare ciò che dichiarano da ciò che è stato provato.

## Dopo ogni problema

Quando un errore, un test fallito o una review porta a una correzione, il lavoro non è finito finché non si è controllato se questa skill poteva evitarlo.

1. Trovare la causa, non solo il sintomo.
2. Chiedersi quale skill `turbopdf-*` avrebbe dovuto dirlo. Se una regola mancava, era sbagliata o poco chiara, correggerla lì.
3. Scrivere la regola generale e il suo perché, non il racconto del singolo caso. Modificare o togliere una regola esistente è meglio che aggiungerne una simile.
4. Non toccare le skill esterne, copiate a revisione fissa: la correzione va nella skill `turbopdf-*` più vicina, che prevale.
5. Annotare la modifica in `docs/LEZIONI.md` (data, problema, causa, skill aggiornata) e dirla all'utente. Se nessuna skill andava cambiata, dire anche questo.
