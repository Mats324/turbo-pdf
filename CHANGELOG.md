# Novità

## 0.1.1 - 30 dicembre 2026

Sostituisce la 0.1.0.

### Nuovo
- La finestra si adatta con regole uniche: la pagina ha sempre il suo spazio, la barra resta su una riga, i pannelli senza posto si aprono sopra la pagina.
- Finestra minima più piccola, 480 × 400, leggibile anche con testi al 200%.
- La ricerca funziona anche nella finestra essenziale.

### Censura
- Un segno da censurare si può togliere: clic e Canc, pulsante accanto, tasto destro, elenco a destra, «Togli tutti i segni». «Annulla» e «Ripeti» valgono anche per i segni.
- Spostando o eliminando pagine, ogni segno resta sulla sua pagina. Prima poteva finire su un'altra.

Licenza Apache-2.0.

### Lettura e modifica
- Schede, miniature, indice, ricerca, commenti, misure, presentazione, lettura ad alta voce.
- Testo, immagini, pagine, moduli, filigrane, numeri, allegati, livelli, segnalibri.
- OCR, conversioni da e verso Office, HTML, Markdown, EPUB; PDF/A-2b.
- Password AES-256, censura verificata, firme digitali, confronto.
- Struttura PDF/UA, controlli di accessibilità, ortografia, pagine e frasi doppie.

### Schede e finestre
- Schede da trascinare fra finestre, bloccare, rinominare, duplicare; preferite, temporanee, riapribili dopo la chiusura.
- Fino a quattro aree, anche con viste diverse dello stesso PDF; scorrimento e zoom insieme.
- Finestre affiancate, a cascata, flottanti, sempre davanti; ritorno al posto quando si ricollega uno schermo.
- Pannelli sospesi, alti quanto serve, ancorabili su tre lati, staccabili; compressi, lasciano le icone per riaprirli.
- Barra di scorrimento veloce con il numero di pagina.
- Ambienti di lavoro con nome e modelli. `Ctrl+Q` chiude tutto e lo ritrova.
- Le schede che non si guardano non occupano memoria.

### Interfaccia
- Testo, note e campi si scrivono direttamente sulla pagina, con le scelte accanto.
- Barre compatte: sotto il puntatore il comando cresce e mostra nome e tasti.
- Nove aree con comandi per nome, ricerca di ogni comando, barre e scorciatoie modificabili.
- Aspetto pieno, Mica o vetro; alto contrasto, tavolozza per il daltonismo, testi fino al 200%.

### Affidabilità
- Finestre, schede e punto di lettura si ritrovano al riavvio.
- Le modifiche non salvate tornano dopo un blocco, anche nei documenti protetti da password.
- Alla chiusura si può salvare tutto, riprendere la prossima volta o scartare.
- Dettagli in [docs/AFFIDABILITA.md](docs/AFFIDABILITA.md).

### Sicurezza
- Le immagini citate da un file Markdown o HTML non possono più indicare un server.
- Gli eseguibili non contengono i percorsi di chi li ha compilati.
- I commenti non portano più il nome utente di Windows: il nome c'è solo se lo si scrive.
- «Non ricordare i documenti» in Personalizza: niente recenti, schede e chiusure sul disco.
- Limiti di tempo e di grandezza contro i PDF costruiti per bloccare il programma.
- Gli allegati salvati sono segnati come arrivati da fuori; le librerie di Windows si caricano solo da Windows.
