---
name: turbopdf-pdf-editing
description: Regole per modificare e salvare PDF in turboPDF senza corromperli - testo, immagini, pagine, annotazioni, moduli, undo, salvataggio incrementale, cifratura, firme digitali, censura (redaction), compressione. Usare per qualunque codice che scrive un PDF o ne cambia il contenuto, e per ogni bug di file danneggiato, font sbagliato, firma invalidata o testo censurato ancora leggibile.
---

# Modifica e salvataggio dei PDF

## Un solo scrittore

Solo `turbopdf-cos` scrive PDF. PDFium disegna e legge, non salva: il salvataggio di `pdfium-render` riscrive il file intero e non espone la modalità incrementale, quindi invaliderebbe le firme. Due scrittori produrrebbero anche due versioni diverse della verità.

Stato del documento = byte originali immutabili + log delle operazioni. Undo e redo si muovono nel log.

**Anteprima di una modifica**: `turbopdf-cos` genera un PDF minimo con la sola pagina modificata e le sue risorse; il worker disegna quello. Così il costo non dipende dalla dimensione del file.

## Salvataggio

| Caso | Modalità |
|---|---|
| Annotazioni, moduli, piccole modifiche | Incrementale (`IncrementalDocument` di lopdf) |
| Documento firmato | Solo incrementale, e solo se i permessi della firma lo consentono; altrimenti avvisare e proporre una copia |
| Censura, rimozione metadati, cambio password, compressione | Riscrittura completa |

Sequenza: scrivere un file temporaneo nella stessa cartella, riaprirlo e controllarlo (numero pagine, xref), poi sostituire in modo atomico. L'originale non si tocca finché il nuovo non è valido. Se il file è cambiato su disco dall'apertura, chiedere.

lopdf tiene in memoria file e oggetti: circa il doppio della dimensione su disco. Aprirlo solo alla prima modifica e avvisare se la RAM non basta.

## Testo

Un PDF contiene glifi posizionati, non paragrafi. I paragrafi sono una ricostruzione.

1. Raggruppare i glifi in righe e blocchi per posizione, font e interlinea.
2. Riscrivere solo gli operatori di testo del blocco toccato; il resto del content stream resta identico byte per byte.
3. Il font incorporato è di solito un sottoinsieme: se manca il glifo, cercare lo stesso font nel sistema, poi uno metricamente simile, incorporarne il sottoinsieme e dirlo all'utente. Mai mostrare quadratini in silenzio.
4. Aggiornare `ToUnicode`, altrimenti ricerca e copia si rompono.
5. Reimpaginare almeno la riga: tenere fermo il resto fa sovrapporre le parole più larghe e lascia vuoti dopo quelle più strette. Considerare anche `Tc` e `Tw`, che cambiano la larghezza con il numero di glifi.
6. Il font di riserva deve avere lo stesso peso e stile (grazie, corsivo, neretto), non solo i glifi.
7. L'elenco dei glifi usati da un font richiede di leggere tutto il documento: farlo una volta, in secondo piano.
8. Il testo nuovo va scritto nel punto del flusso dov'era il vecchio, non in fondo: l'ordine del flusso è l'ordine di lettura per copia, confronto, esportazione e lettori di schermo.
9. Reimpaginare guardando ciò che sta intorno: colonne strette, trattini di fine riga, apici, figure e filetti sono ostacoli. Se il testo non entra, ridurre il corpo entro un limite e dirlo.
10. Alcuni glifi non hanno un carattere Unicode: non riscriverli a memoria, riusare i codici originali.
11. Il testo può stare in un Form XObject condiviso da più pagine: copiarlo prima di modificarlo.

Per scritture complesse (arabo, indiane) serve lo shaping. Finché non c'è, dichiarare il limite.

La prima modifica di testo carica i font di sistema e legge tutte le pagine per sapere quali caratteri ogni font contiene. Si fa una volta (`Codes`) e in anticipo (`Editor::warm`), mentre l'utente scrive. Un clic arrivato a pagina non pronta si tiene da parte, non si applica a ciò che c'era prima.

## Pagine

Unendo o estraendo pagine vanno portati risorse ereditate, destinazioni, segnalibri, campi modulo (rinominando i nomi in conflitto), etichette di pagina e livelli. Dopo un'estrazione eliminare gli oggetti orfani: altrimenti il file conserva le pagine che l'utente credeva rimosse.

## Annotazioni e moduli

Scrivere sempre l'appearance stream (`/AP`): senza, ogni lettore disegna a modo suo o non disegna. XFA: lettura e compilazione di base; segnalare i moduli dinamici non supportati. JavaScript nei PDF: disattivato; i calcoli comuni si reimplementano.

## Censura

Un rettangolo nero sopra il testo non è una censura. Quando si applica:

1. Rimuovere i glifi dal content stream, compresi i Form XObject. Un modulo o un'immagine sostituiti vanno tolti anche dalle risorse della pagina: finché un nome li raggiunge, il testo è ancora nel file.
2. Sovrascrivere i pixel delle immagini coinvolte e ricodificarle.
3. Eliminare annotazioni, valori dei moduli, testo OCR invisibile, `ActualText`, segnalibri, metadati XMP e allegati che ripetono il contenuto.
   Anche la copia XML del modulo (`XFA`) ripete testi e valori: toglierla sempre, pure quando si censura per area e non c'è un termine da cercare. Script e testi formattati possono stare in flussi (`JS`, `RC`, `RV`), non solo in stringhe.
4. Riscrivere il file per intero, senza revisioni precedenti.
   Controllare anche l'eccesso: contare le lettere tolte e confrontarle con quelle attese. I riquadri dei caratteri comprendono aria sopra, sotto e ai lati: senza tenerne conto spariscono in silenzio lettere delle righe vicine.
5. Riaprire il risultato, estrarre il testo e cercare i termini nei flussi decompressi. Se si trova qualcosa, l'operazione è fallita e il file non viene consegnato.

Eventuali rilevamenti automatici (nomi, IBAN, codici fiscali) sono proposte da confermare.

## Strutture ordinate

Alberi dei nomi e dei numeri sono ordinati e hanno `Limits`: se si cambia una chiave, riscrivere l'albero intero. I flussi di oggetti di lopdf non sono compressi se non lo si chiede: controllare la dimensione del risultato, non solo che si apra. `PieceInfo` e miniature sono dati di lavoro di altri programmi: comprimendo si tolgono, spesso pesano più delle pagine.

## Firme

- È firmato solo un campo `Sig` con un valore. I diritti d'uso (`UR3`) sono firme di altro genere e non rendono firmato il documento.
- La chiave privata resta nell'archivio certificati di Windows o nel token: si chiede a CNG di firmare l'hash.
- PAdES: `ByteRange` riservato, CMS staccato, marca temporale opzionale. La marca temporale usa la rete, quindi va detto.
- Distinguere sempre nell'interfaccia firma elettronica (immagine) e firma digitale (certificato).
- Prima di modificare leggere il livello DocMDP: 1 vieta tutto, 2 ammette i moduli, 3 anche le annotazioni.
- In verifica riportare separatamente: integrità, attendibilità del certificato, modifiche successive alla firma.
- Non scrivere primitive crittografiche. Far verificare il risultato da un secondo programma.

## Cifratura

Scrivere AES-256 (R6); RC4 solo in lettura. I permessi (divieto di stampa o copia) sono una richiesta ai lettori, non una protezione: dirlo nell'interfaccia. Per aprire un file protetto serve la password; turboPDF non tenta di indovinarla.

## Attorno alle pagine

- Indice, allegati, livelli, proprietà e accessibilità stanno in `extras.rs`. Ciò che punta alle pagine (indice, segni, allegati) si rilegge dopo ogni operazione con lo `Snapshot`: letto una volta sola, dopo uno spostamento porta alla pagina sbagliata.
- Proprietà classiche e XMP si scrivono insieme, conservando la dichiarazione PDF/A.
- Un allegato tolto richiede la riscrittura del file, o il contenuto resta recuperabile. Un allegato non si apre mai da turboPDF: si salva.
- Le copie di recupero nascono da `Editor::draft`: in coda all'originale quando si può, così una firma resta valida, e cifrate se il documento lo è, anche quando si è appena chiesto di togliere la password.
- Ogni scrittura su un percorso scelto dall'utente passa prima da `Workspace::may_write`: sopra un file aperto in un'altra scheda si rifiuta, o quella resta col contenuto vecchio e salvandola cancella il nuovo.
- Un documento ripreso (`Editor::resume`) si salva al posto dell'originale solo se quel file è ancora com'era. Altrove si salva sempre: un messaggio che consiglia «Salva con nome» va provato, o si scopre che fallisce anche quello.
- Ogni strada che salva, compresa la domanda alla chiusura, passa dal controllo sulla firma.

## Struttura PDF/UA (`tag.rs`)

- Si aggiungono solo segni attorno agli operatori esistenti: testo estratto e disegno devono restare uguali. Controllarlo su documenti veri, non solo nei test.
- Ordine: prima si formano le righe, poi si va da sinistra a destra. Un confronto «quasi uguale» dentro un ordinamento fa fermare il programma.
- Un font senza `Encoding` usa la codifica scritta nel font. Se non si riesce a leggerla, nessuna corrispondenza: una supposta fa leggere lettere sbagliate.
- Descrizioni, intestazioni di tabella e dichiarazione PDF/UA non si inventano. Nel dubbio si lascia fuori e si chiede.
- Verifica: `turbopdf-cli struttura`, `ascolta`, poi veraPDF `--flavour ua1`.

## Ciò che si segna sulle pagine

- Ogni cosa che si può aggiungere si deve poter togliere: clic e Canc, tasto destro, elenco, «Annulla». Vale anche per ciò che non è ancora nel file, come i segni da censurare.
- Un dato legato a una pagina non si tiene per numero attraverso una modifica: le pagine si spostano. `follow` in `doc.rs` dice dove è finita ognuna. Nella censura un numero vecchio toglie il contenuto sbagliato e lascia quello segreto.

## Dopo ogni problema

Quando un errore, un test fallito o una review porta a una correzione, il lavoro non è finito finché non si è controllato se questa skill poteva evitarlo.

1. Trovare la causa, non solo il sintomo.
2. Chiedersi quale skill `turbopdf-*` avrebbe dovuto dirlo. Se una regola mancava, era sbagliata o poco chiara, correggerla lì.
3. Scrivere la regola generale e il suo perché, non il racconto del singolo caso. Modificare o togliere una regola esistente è meglio che aggiungerne una simile.
4. Non toccare le skill esterne, copiate a revisione fissa: la correzione va nella skill `turbopdf-*` più vicina, che prevale.
5. Annotare la modifica in `docs/LEZIONI.md` (data, problema, causa, skill aggiornata) e dirla all'utente. Se nessuna skill andava cambiata, dire anche questo.
