# Lezioni

Problemi incontrati e regole che ne sono nate. La regola vive nella skill; qui resta la traccia.

| Data | Problema | Causa | Skill aggiornata |
|---|---|---|---|
| 2026-12-28 | Il fallimento della compilazione è passato inosservato | `cargo build \| tail` restituisce il codice di `tail` | architecture |
| 2026-12-28 | `rust_i18n` va in errore | Il percorso contiene `{` e `]`; Git Bash annulla il collegamento | architecture |
| 2026-12-28 | gpui-component non compila con il fork | Campo privato in `rf-gpui` | architecture, glass-ui |
| 2026-12-28 | Ucciso un worker, quasi tutti i tasselli persi | Errore di canale trattato come errore di pagina | architecture |
| 2026-12-28 | Prova di caduta del worker apparentemente riuscita | Il processo veniva ucciso a lavoro finito | verify |
| 2026-12-28 | App creduta lenta: 29 fps | Limite di GPUI per le finestre non attive | render-pipeline |
| 2026-12-28 | Lavoro UI sovrastimato | `GPUI_FRAME_LOG` include l'attesa del vsync | render-pipeline |
| 2026-12-28 | Finestra creduta bloccata | Era ridotta a icona | render-pipeline |
| 2026-12-28 | Pagine bianche nei salti lunghi | Mancava una versione leggera di tutto il documento | render-pipeline |
| 2026-12-28 | Circa 1 GB di RAM nei worker con immagini grandi | Pagine aperte limitate in numero, non in byte | render-pipeline |
| 2026-12-28 | Parole sovrapposte nonostante i controlli verdi | Nessuna reimpaginazione; nessuno guardava l'immagine | pdf-editing, verify |
| 2026-12-28 | Verdetto negativo di pyHanko su un file corretto | Limite del validatore | verify |
| 2026-12-28 | Titolo illeggibile con Mica | Tema di Windows e dell'app diversi | glass-ui |
| 2026-12-28 | Script di controllo interrotto su lettere polacche | Console Windows in cp1252 | verify |
| 2026-12-28 | Dopo il cambio di sigla, crate scambiati per skill | Stesso prefisso `turbopdf-` | architecture, CLAUDE.md |
| 2026-12-28 | Testo censurato ancora nel file | Modulo originale raggiungibile dalle risorse della pagina | pdf-editing |
| 2026-12-28 | Albero dei nomi guasto dopo la censura | Chiavi cambiate senza riordinare né aggiornare `Limits` | pdf-editing |
| 2026-12-28 | File salvati più grandi del previsto | Flussi di oggetti non compressi da lopdf | pdf-editing |
| 2026-12-28 | Confronto e copia fuori ordine dopo una modifica | Testo nuovo scritto in fondo al flusso | pdf-editing |
| 2026-12-28 | Trattini, apici e sovrapposizioni nel testo modificato | Reimpaginazione cieca verso ciò che sta intorno | pdf-editing |
| 2026-12-28 | Documento con diritti d'uso creduto firmato | Contati tutti i campi firma, anche vuoti o `UR3` | pdf-editing |
| 2026-12-28 | Campi compilati invisibili | `FPDF_ANNOT` non disegna i widget | render-pipeline |
| 2026-12-28 | Dopo il salvataggio si vedeva il file di prima | Tasselli legati al vecchio documento | render-pipeline |
| 2026-12-28 | Ricerca vuota dopo l'OCR | Risultati non rifatti quando cambia la pagina | render-pipeline |
| 2026-12-28 | Scorciatoie mute dopo menu, pannelli e finestre | Fuoco rimasto a un elemento sparito; prima corretto caso per caso, poi una volta per tutte | glass-ui |
| 2026-12-28 | Un valore sbagliato chiudeva la finestra e perdeva il testo | Invio gestito anche dalla finestra di dialogo | glass-ui |
| 2026-12-28 | Finestre di dialogo trasparenti | Fondo del tema reso trasparente per Mica | glass-ui |
| 2026-12-28 | Strumenti dell'immagine visibili in altre modalità | Selezione mai azzerata | glass-ui |
| 2026-12-28 | PDF/A respinti da veraPDF | `Interpolate`, metadati interni, vecchie firme | convert-ocr |
| 2026-12-28 | Word pieno di frammenti al posto di una figura | Disegni vettoriali esportati a pezzi; misure nei moduli annidati non riportate alla pagina | convert-ocr, render-pipeline |
| 2026-12-28 | Codice esportato come tabella, «na¨ıve» | Spaziatura fissa e accenti separati ignorati | convert-ocr |
| 2026-12-28 | La skill indicava `krilla` e `docx-rs`, mai usati | Skill non aggiornata dopo la scelta | convert-ocr |
| 2026-12-28 | Messaggio fra due copie del programma perso a caso | Canale chiuso prima della lettura | architecture |
| 2026-12-28 | Dieci minuti persi per un errore di tipo | Compilazione completa senza controllo preliminare | architecture |
| 2026-12-28 | Opzione sbagliata letta come nome di file | La riga di comando non rifiutava le opzioni ignote | nessuna: corretto nel codice |
| 2026-12-28 | Censura di un modulo respinta dal controllo finale | Seconda copia del testo nell'XML `XFA`; per area sarebbe passata inosservata | pdf-editing |
| 2026-12-28 | «Comprimi» meno efficace di «Pulisci» | Dati privati di Illustrator (`PieceInfo`) conservati | pdf-editing |
| 2026-12-28 | Pulsante uscito dal pannello | Testo flessibile senza larghezza minima zero | glass-ui |
| 2026-12-28 | La censura toglieva lettere delle righe vicine | Riquadri dei caratteri più alti delle lettere; si controllavano solo i residui, non l'eccesso | pdf-editing |
| 2026-12-28 | Interfaccia bocciata: troppo spoglia, funzioni difficili da trovare | La skill chiedeva di nascondere gli strumenti e di affidarsi alla ricerca; 28 comandi in un solo menu | glass-ui: principi e struttura nuovi |
| 2026-12-28 | Pulsanti principali neri con il tema nuovo | I componenti hanno colori propri oltre a `primary` | glass-ui |
| 2026-12-28 | Sei colori d'area su otto sotto 4,5:1 nel tema chiaro | Contrasto scelto a occhio e calcolato sul bianco, non sul fondo dell'area scelta | glass-ui; test `area_colours_can_be_read` |
| 2026-12-28 | Barra in alto creduta grigia per difetto | `PrintWindow` non riprende Mica e vetro | glass-ui |
| 2026-12-28 | L'app si chiudeva al primo avvio | Un'entità letta mentre si stava disegnando | glass-ui: regola sotto «Principi del codice» |
| 2026-12-28 | Dopo la firma a mano gli altri commenti diventavano blu scuro | La firma cambiava la penna comune | nessuna: corretto nel codice |
| 2026-12-28 | L'indice portava alla pagina sbagliata dopo aver tolto pagine | Letto una volta sola all'apertura | pdf-editing |
| 2026-12-28 | La riga di comando si interrompeva con `| head` | Errore di scrittura non previsto | nessuna: corretto nel codice |
| 2026-12-28 | Lingua riconosciuta come spagnolo da una sola «y» | Soglia solo in proporzione, senza un minimo | nessuna: corretto e coperto da un test |
| 2026-12-28 | Prova della finestra che avrebbe chiuso quella dell'utente | Lo strumento fermava ogni `turboPDF.exe` | verify |
| 2026-12-28 | Aggiungere voci di Windows ha ricompilato tutto per oltre 6 minuti | La libreria `windows` è condivisa con GPUI | architecture |
| 2026-12-28 | Struttura con 85.000 paragrafi, uno per riga, in un documento di 753 pagine | Corpo del carattere dichiarato 1 e ingrandito dalla matrice; la prima ipotesi era sbagliata e peggiorava un altro file | convert-ocr |
| 2026-12-28 | Lettere sbagliate nella corrispondenza Unicode («{» letta «f») | Codifica standard supposta per font con una codifica propria | pdf-editing |
| 2026-12-28 | Ordinamento interrotto su un documento grande | «Quasi alla stessa altezza» non è un ordine totale | pdf-editing |
| 2026-12-28 | La barra «Modifica» usciva dal bordo | Comandi aggiunti a un'area già piena | glass-ui: nuova area «Controlla» |
| 2026-12-28 | Finestre di dialogo tagliate con testi al 200% | Larghezze fisse in pixel | glass-ui e interfacce-su-misura |
| 2026-12-28 | Frecce perse premendo in fretta | Il passo dopo leggeva la posizione non ancora aggiornata | glass-ui |
| 2026-12-28 | Ortografia piena di falsi errori | Parole spezzate a fine riga con un trattino speciale | convert-ocr |
| 2026-12-28 | Strumenti di prova spariti dalla cartella temporanea | Pulizia automatica dei file vecchi | verify |
| 2026-12-29 | Preferenze perse chiudendo subito, o tornate indietro | Scritture lanciate in ordine libero e mai aspettate all'uscita | architecture: sezione «Continuità» |
| 2026-12-29 | Finestre, schede e punto di lettura mai ricordati; modifiche al sicuro solo dopo 20 secondi | Il recupero era pensato solo per il documento, non per la sessione | architecture; `docs/AFFIDABILITA.md` |
| 2026-12-29 | Scegliendo «Salva» alla chiusura una firma si rompeva senza avviso | Seconda strada per salvare, senza il controllo della prima | pdf-editing |
| 2026-12-29 | `Ctrl+S` mentre si scriveva in un campo non salvava il testo | Il campo si confermava solo perdendo il fuoco | architecture |
| 2026-12-29 | «Usa Salva con nome» falliva a sua volta se l'originale era cambiato | Consiglio mai provato | pdf-editing |
| 2026-12-29 | Pagine sbagliate possibili salvando durante un'altra modifica | Il file di destinazione stava in un campo condiviso | architecture |
| 2026-12-29 | Copie di recupero mai fatte per i file con password, e rimaste dopo «Salva con nome» | Copia sempre in chiaro; nome della copia legato al percorso | pdf-editing |
| 2026-12-29 | L'app si chiudeva al riavvio con lavoro da recuperare, e poteva farlo con «Unisci» dal tasto destro | Avviso mandato mentre la finestra si costruiva; provato solo il primo avvio | architecture, verify |
| 2026-12-29 | Allargando la finestra la pagina tornava in cima | Scorrimento ricalcolato dalla pagina, benché già indipendente dallo zoom | nessuna: corretto nel codice |
| 2026-12-29 | Ricerca, schede e ogni pulsante della barra del titolo muti al clic vero | Windows li considerava zona per spostare la finestra; le prove mandavano il clic direttamente alla finestra e non se ne accorgevano | glass-ui, verify, interfacce-su-misura; `tools/comandi.py` |
| 2026-12-29 | Nessuna scorciatoia dopo «Personalizza» ed Esc | Fuoco dato al documento mentre era mostrata la Home | glass-ui |
| 2026-12-29 | Tasti dello strumento muti dopo averlo scelto dalla barra | Il fuoco restava sul pulsante | glass-ui |
| 2026-12-29 | Avvisi sopra la barra dei comandi | Posizione predefinita del componente mai verificata dopo un'azione | glass-ui |
| 2026-12-29 | Modifica del testo in una finestra di dialogo giudicata antiquata, con metà delle opzioni del motore mai offerte | La skill non diceva di scrivere sulla pagina; nessuno confrontava motore e finestra | glass-ui: «Scrivere sulla pagina» |
| 2026-12-29 | Riaprendo un paragrafo appena cambiato compariva quello vecchio | Prima modifica lenta (elenco dei font, lettura di tutte le pagine) e clic accettato a pagina non pronta | pdf-editing |
| 2026-12-29 | Dichiarato «provato» ciò che un utente trovava rotto | Provate le funzioni, non i pulsanti | verify: ogni comando visibile si preme |
| 2026-12-29 | Staccando una scheda il programma si chiudeva | Una funzione comune, chiamata anche mentre la finestra si costruisce, ha iniziato a chiedere delle finestre di dialogo | architecture |
| 2026-12-29 | Rilascio di una scheda ignorato se la finestra non aveva ancora ridisegnato | L'ascolto nasceva solo a trascinamento iniziato, un fotogramma dopo | glass-ui: «Trascinare» |
| 2026-12-29 | Invio muto nelle domande aperte da un menu | Il menu, chiudendosi, ridà il fuoco al suo pulsante | glass-ui |
| 2026-12-29 | Trenta schede con il nome ridotto a «doc…» | Larghezza minima pensata per poche schede; visto solo guardando la foto | glass-ui |
| 2026-12-29 | Prove di tastiera fallite tutte insieme | Lanciate in parallelo: i tasti modificatori di Windows sono in comune | verify |
| 2026-12-29 | Programmi di prova rimasti aperti | Una prova interrotta a metà non li fermava | verify: `tools/schede.py` |
| 2026-12-29 | «Salva con nome» scriveva sopra un file aperto in un'altra scheda | Con una scheda sola non poteva succedere: aggiungendo le schede nessuno aveva ricontrollato le scritture | pdf-editing: `may_write` |
| 2026-12-29 | Memoria a 705 MB scorrendo in fretta 40 schede | Limite per documento, senza un tetto complessivo | nessuna: corretto nel codice, misura in `docs/FINESTRE.md` |
| 2026-12-29 | Corretta una perdita di memoria grafica che non c'era, poi tolta | Modifica scritta prima della misura | verify: prima misurare; `tools/chiuse.py` |
| 2026-12-29 | Pannelli a tutta altezza, e nessun comando per riaprirli una volta chiusi | La bozza approvata non era citata in nessuna skill; provata l'apertura, non il ritorno | glass-ui: «Pannelli sospesi» |
| 2026-12-29 | Pagina non riadattata dopo aver compresso i pannelli | Ridisegno chiesto durante il disegno, e perso | glass-ui |
| 2026-12-29 | Prove dei pulsanti con «0 pulsanti» | Windows a volte non restituisce l'elenco dei controlli | nessuna: `tools/comandi.py` ora lo richiede |
| 2026-12-29 | Il nome utente di chi compila era negli eseguibili | Rust ci scrive i percorsi dei sorgenti; controllata la repository, mai il pacchetto | architecture; `build.ps1` li toglie, `pacchetto.ps1` si ferma se ne trova |
| 2026-12-29 | Un Markdown o HTML altrui poteva far contattare un server cercando un'immagine | Percorso letto dal documento e aperto senza controllarlo | architecture: percorsi ostili |
| 2026-12-29 | Scritto che al processo dei PDF manca la rete, ma il sistema non gliela vieta | Obiettivo descritto come fatto | architecture, `SECURITY.md` |
| 2026-12-29 | Ogni commento portava dentro il PDF il nome utente di Windows | Valore iniziale comodo, mai pensato come dato che esce dal PC | architecture: «Privacy» |
| 2026-12-29 | Una pagina costruita apposta teneva occupato il motore per sempre | Limite di memoria ma non di tempo; provati file rotti, non ostili | architecture, verify: `tools/ostili.py` |
| 2026-12-29 | Compilazione fallita per risorse di Windows esaurite | Due compilazioni insieme mentre l'utente usava il PC | verify |
| 2026-12-30 | Il README mostrava una disposizione che non c'era più | Immagini fatte a mano, che nessuna regola diceva di rifare | verify: `tools/immagini.py` |
| 2026-12-30 | La pubblicazione si sarebbe fermata sul proprio file SHA-256 | Scritto con a capo di Windows, letto da Linux; la procedura non si poteva provare senza pubblicare | verify: «Rilascio» |
| 2026-12-30 | Due prove fallite a programma sano | Una cliccava punti della vecchia disposizione, l'altra pretendeva un salvataggio non interrotto a tempo | verify: tabella «Quali prove» |
| 2026-12-30 | In mezza finestra la barra copriva la pagina con tre righe e i pannelli la riducevano al 33% | Soglie di larghezza sparse, nessuna garantiva spazio alla pagina; provate solo finestre grandi | glass-ui: «Adattarsi allo spazio»; verify: `tools/adatta.py` |
| 2026-12-30 | Un segno da censurare non si poteva togliere, e spostando le pagine finiva su un'altra | Provato solo il percorso che applica; il segno ricordava il numero della pagina, non la pagina | pdf-editing: «Ciò che si segna sulle pagine»; prova `segni` in `tools/schede.py` |
