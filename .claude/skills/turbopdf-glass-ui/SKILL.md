---
name: turbopdf-glass-ui
description: Interfaccia di turboPDF in GPUI - struttura delle schermate, tema 2026, materiale liquid glass opzionale, animazioni, accessibilità. Usare per ogni modifica visibile all'utente (finestre, barre, pannelli, icone, colori, transizioni, testi) e per qualunque lavoro su vetro, trasparenza, sfocatura o Mica.
---

# Interfaccia e vetro

Prima di disegnare leggere `gpui-kit-design-guides`; per le API `gpui-kit`; per i movimenti `ui-animation`. Questa skill aggiunge solo ciò che è specifico di turboPDF. Le skill liquid glass per SwiftUI o CSS non si applicano: qui non c'è né uno né l'altro.

## Principi

Scelti dall'utente, in ordine di precedenza quando si scontrano:

1. **Immediatezza**: ogni operazione si trova subito e in pochi passaggi. Un comando raggiungibile solo dalla ricerca o da un menu generico per molti non esiste: ogni operazione sta sulla barra di un'area (`bar.rs`, un test lo controlla).
2. **Efficienza**: nessuna attesa o conferma ingiustificata. Se manca il documento, si chiede il file e si prosegue con il comando scelto.
3. **Chiarezza**: si vede cosa sta succedendo e cosa si può fare. Il nome è sempre a un passaggio di puntatore, o fisso se lo si chiede; le opzioni stanno accanto a ciò che si modifica o nel pannello a destra, non in una finestra che copre la pagina.
4. **Accessibilità universale**: tutto da tastiera, con nome per i lettori di schermo, leggibile a 130%, comprensibile senza colori.
5. **Piacevolezza**: superfici ordinate, gerarchia evidente, niente decorazioni.

«Minimalista» vale per le decorazioni, non per le funzioni: la prima interfaccia nascondeva 28 comandi in un menu ed è stata bocciata come troppo spoglia.

## Struttura

- **Barra del titolo**: schede, ricerca comandi (`Ctrl+K`), aspetto, annulla, ripeti, stampa, salva.
- **Colonna a sinistra**: Home e le aree Leggi, Commenta, Modifica, Pagine, Converti, Moduli, Proteggi, Firma, Controlla (`Alt+1`…`Alt+9`), assistente; stretta, si apre al passaggio.
- **Barra dei comandi**: gli strumenti dell'area, a gruppi, larga quanto serve; il nome compare sotto il puntatore. L'utente nasconde ciò che non usa.
- **Pannello sinistro**: miniature, indice, ricerca, allegati e livelli. **Pannello destro**: proprietà dello strumento o dell'oggetto scelto, oppure assistente. Larghezza, visibilità e barra si ricordano; «Ripristina la disposizione» torna all'inizio.
- **Home**: azioni prima, poi recenti con anteprima.
- Codice: `workspace.rs` logica, `shell.rs` telaio, `inspect.rs` pannello destro, `home.rs` Home e aspetto, `ui.rs` pezzi comuni. I tasti disegnati a mano nascono da `ui::press`, che porta ruolo, nome, tastiera e fuoco visibile.

Una scheda può passare a un'altra finestra: gli ascolti stanno in `listening` per documento. Aprire un file già aperto porta alla sua scheda; una seconda vista nasce solo da «Duplica» o dalle aree. Schede, aree, pannelli e ambienti: `docs/FINESTRE.md`.

## Pannelli sospesi

La direzione scelta è la C di `docs/grafica/modello.html`: guardarla prima di cambiare la disposizione.

- Colonna, barre e pannelli sono schede sospese, alte quanto il contenuto, in tutti i materiali e non solo con il vetro. Nessuna occupa per forza tutta l'altezza.
- Ciò che si comprime lascia sempre in vista il comando per riaprirlo, nello stesso punto.
- Un `uniform_list` non sa quanto è alto: la misura la dà `Workspace::natural`.
- `window.refresh()` chiamato durante il disegno va perso: usare `window.on_next_frame`.

## Adattarsi allo spazio

- Decide solo `core/adapt.rs`, in rem, e ha le sue prove. Una soglia di larghezza scritta altrove riporta il difetto di prima: ogni pezzo si credeva solo, e insieme lasciavano alla pagina metà finestra.
- Prima la pagina: un pannello sta accanto solo se le lascia il suo minimo, altrimenti si apre sopra.
- La barra non va mai a capo: tre righe coprono il documento. Ciò che non sta finisce in un menu con nome e tasti, mai nascosto e basta.
- Aprire e chiudere un lato passa da `open_side`, `fold_side`, `toggle_side`; per sapere se si vede, `visible`. Leggere `layout.left` dice solo che cosa vuole l'utente, non che cosa c'è sullo schermo.
- Ogni elemento nuovo attorno alla pagina si guarda a 1500, 1000, 766 e 480 di larghezza, e con testi al 200%.

## Principi del codice

- Durante il disegno di `Workspace` non si può leggere `ws.read(cx)`: il programma si chiude. Un pezzo usato sia dentro il disegno sia in un riquadro o una finestra prende i dati da `settings(cx)` o come argomenti.
- Un comando nuovo va in `commands.rs` e nella barra di un'area in `bar.rs`; nomi brevi fino a 15 lettere.
- Nei test di ogni file che importa `gpui_kit::*` niente `use super::*`: GPUI esporta un proprio `test` che si sovrappone a quello di Rust.

## Personalizzazione

Metodo generale nella skill `interfacce-su-misura`. Qui:

- Scelte in `Settings` e `Layout`; `ui::style()` le rende disponibili al disegno. Un campo nuovo d'aspetto va anche in `PROFILE`, mai uno personale.
- Tutto si cambia nella pagina «Personalizza» (`custom.rs`), e sul posto con il tasto destro. Barre: `bar::shown` legge quella dell'utente; i nomi dei comandi nei file sono il `Debug` di `Cmd`, quindi rinominare una variante fa perdere la scelta.
- Un'area ha al massimo una dozzina e mezza di comandi: oltre, la barra esce dal bordo.
- Larghezze di finestre e pannelli in rem o con un minimo legato ai testi: a 200% i pixel fissi tagliano.
- Le azioni ripetute da tastiera aggiornano subito lo stato visibile, poi chiedono al motore.
- Ogni gesto di trascinamento ha un equivalente: Invio posa, frecce spostano, Maiusc e frecce ridimensionano, «Prima» e «Dopo» riordinano.

## Materiali

L'utente sceglie, al primo avvio e poi dalla tavolozza in alto (`Ctrl+Maiusc+G` accende o spegne il vetro); il predefinito è Solido.

| Livello | Uso | Come |
|---|---|---|
| Solido | Risparmio energia, contrasto elevato, desktop remoto | Colore del tema |
| Mica | Opzionale su Windows 11 | `WindowBackgroundAppearance::MicaBackdrop` |
| Vetro finestra | Opzionale | crate `rf-glass` (MIT) di rustyfiles: rifrange ciò che sta dietro la finestra |
| Vetro interno | Barra, pannelli e stato sopra le pagine | `Workspace::pane` e `Doc::paint_frost`, vedi sotto |

**Vincolo del vetro finestra** (verificato nei sorgenti, dicembre 2026): `rf-glass` crea un target DirectComposition inferiore, ma GPUI 0.3.0 ufficiale occupa già quello e il vetro fallisce con `DCOMPOSITION_ERROR_WINDOW_ALREADY_COMPOSED`. Serve il fork `gelenmedya/rf-gpui`, applicato con `[patch.crates-io]` a una revisione fissa, come fa rustyfiles. Con gpui-kit 1.2 funziona correggendo una riga di gpui-component (`vendor/`).

**Vetro interno**: `rf-glass` non vede il contenuto della nostra finestra e GPUI 0.3 non ha una sfocatura dello sfondo. Le pagine occupano tutta la finestra, ma si impaginano nella parte libera (`Doc::free`). Ogni pannello registra il proprio riquadro nella preparazione del fotogramma (`holes`); poi le pagine nitide si disegnano tutt'intorno e il pannello disegna sotto di sé la versione piccola già sfocata, più una tinta. Così dove non c'è pagina si vede il vetro vero della finestra. Non si può cancellare ciò che è già disegnato in una finestra trasparente: va evitato di disegnarlo.

## Regole del vetro

- Mica e barra del titolo seguono il tema di Windows, non quello dell'app: allineare i due (nel fork `set_frame_dark`), altrimenti testo scuro finisce su fondo scuro.
- Solo sui controlli fluttuanti. Mai sulla pagina, mai sotto testo lungo, mai vetro su vetro.
- Il contrasto si garantisce con la tinta sullo sfondo peggiore: 4,5:1 per il testo, 3:1 per icone e bordi. Una pagina bianca sotto testo chiaro è il caso da provare per primo.
- Si spegne da solo con: trasparenza disattivata in Windows, contrasto elevato, risparmio batteria, desktop remoto, errore del motore.
- Se il vetro porta un fotogramma fuori budget, si toglie il vetro.

- Con Mica o vetro il fondo del tema è trasparente: finestre, menu e avvisi devono dichiarare un colore pieno (`popover`), altrimenti si legge la pagina attraverso.

## Fuoco e finestre di dialogo

- Un elemento che sparisce si porta via il fuoco e tutte le scorciatoie smettono di rispondere, senza errori. Non rimediare caso per caso: la finestra principale controlla a ogni disegno se il fuoco è ancora suo e, se dopo un fotogramma nessuno l'ha preso, lo riporta al documento.
- In una finestra di dialogo Invio passa da `on_ok`, che per difetto chiude. Un modulo con controlli deve restituire `false` e chiudersi da solo quando i valori vanno bene: altrimenti un errore fa sparire ciò che si era scritto.
- Gli strumenti legati a una selezione spariscono cambiando modalità: azzerare la selezione, non solo nasconderla.
- Un menu che si chiude ridà il fuoco al suo pulsante, dopo l'azione scelta: una finestra di dialogo aperta da lì deve riprenderselo con `window.defer`, anche se non ha campi.
- Provare ogni percorso anche da tastiera e con un valore sbagliato, partendo da un menu: è lì che emergono questi tre difetti.

## Trascinare

- Il rilascio si ascolta sempre, non solo a trascinamento iniziato: chi si accende dopo arriva un fotogramma tardi, e su un PC carico il gesto si perde.
- Fuori dalla finestra nessun elemento riceve il rilascio: serve `window.on_mouse_event`, e la finestra sotto il puntatore la dice Windows (`system::window_at`).
- La presa si calcola da dove si è premuto, non dal primo movimento.
- Prima di lasciare si vede dove cadrà. Ogni gesto ha un comando nel menu.
- Le regole (posto, meta, misure) sono funzioni pure in `turbopdf-core`, con i loro test: `board.rs`, `dock.rs`, `session::slot`.

## Movimento

- 120–200 ms per i controlli, fino a 280 ms per i pannelli. Molle senza rimbalzo visibile, interrompibili.
- Scorrimento, zoom e scrittura non si animano oltre la risposta diretta alla mano.
- Scorciatoie da tastiera: effetto immediato, senza transizione.
- Rispettare "riduci animazioni" di Windows.

## Aspetto

- Tema chiaro, scuro e automatico. L'area intorno alla pagina è neutra, per non falsare i colori del documento. L'inversione dei colori della pagina è un comando separato.
- Un colore per area (`ui::hue`), sempre insieme a nome e icona: orienta, non informa da solo. L'azione principale resta blu ovunque. Un test controlla il contrasto 4,5:1 anche sull'area scelta. Niente sfumature decorative.
- I componenti hanno colori propri oltre a `primary` (`button_primary`, `slider_bar`): vanno impostati con il tema, o restano neri.
- Numeri a larghezza fissa per pagine e zoom.
- Un testo flessibile accanto a pulsanti vuole `min_w_0()`, altrimenti li spinge fuori quando ne compare uno in più.
- Tutti i testi passano dalla localizzazione, italiano e inglese dall'inizio. Le etichette sono verbi: "Unisci", non "Strumento di unione".

## Accessibilità

Ogni comando ha tastiera, nome accessibile e focus visibile. `F6` passa fra le aree, `Esc` torna alla lettura. Il testo della pagina va esposto a UI Automation. Bersagli di almeno 32 px, 44 px in modalità tocco.

## Prima di finire

`PrintWindow` non riprende Mica né vetro e li mostra grigi: per giudicarli serve `guida.py schermo:<file>`. Se turboPDF è già aperto dall'utente, pilotare la copia di prova con `pid:` e non toccare la sua.

Guardare la finestra vera con uno screenshot, non solo il codice: chiaro, scuro, contrasto elevato, 100% e 200% di scala, finestra stretta, vetro acceso e spento.

## Interazione, dopo la seconda bocciatura

- **Barra del titolo**: ogni elemento cliccabile vuole `.occlude()`, o Windows lo legge come zona per spostare la finestra e il clic muore. Vale anche per ciò che sembra funzionare nelle prove.
- **Barre compatte**: larghe quanto i comandi che contengono, centrate sul documento. Sotto il puntatore l'icona cresce e compare il nome, ma il posto del comando non cambia mai: ciò che si sposta mentre lo si punta si manca. La colonna si apre sopra il documento, dopo 140 ms, senza spingerlo.
- **Animazioni al passaggio** (`ui::glow`): valore che si avvicina alla meta a ogni fotogramma, così si inverte senza scatti. Fermo con «riduci animazioni».
- **Fuoco**: dalla barra si torna al documento (`press_tool`), o i tasti dello strumento non rispondono. Mai dare il fuoco a qualcosa che non è disegnato: sulla Home il documento non lo è.
- **Puntatore** (`Doc::aim`): dice che cosa farà il clic, e ciò che toccherebbe si illumina. Uno strumento nuovo aggiunge lì la sua forma.
- **Avvisi** in basso: in alto coprono i comandi.

## Scrivere sulla pagina (`write.rs`)

- Testo, note, commenti e campi si scrivono dove stanno, con la barra delle scelte accanto. Una finestra di dialogo serve solo per ciò che non ha un posto sulla pagina.
- Ogni opzione del motore (`Restyle`) ha il suo comando accanto al testo. Aggiungendone una al motore, aggiungerla lì.
- Uscire conferma (Esc, clic fuori, Salva, cambio area); solo la X lascia com'era.
- Il testo confermato resta in vista finché la pagina nuova non è pronta, altrimenti lampeggia quello vecchio.
- `Write` è un contesto di tasti: lì `Ctrl+B` e `Ctrl+I` vincono su quelli generali.

## Dopo ogni problema

Quando un errore, un test fallito o una review porta a una correzione, il lavoro non è finito finché non si è controllato se questa skill poteva evitarlo.

1. Trovare la causa, non solo il sintomo.
2. Chiedersi quale skill `turbopdf-*` avrebbe dovuto dirlo. Se una regola mancava, era sbagliata o poco chiara, correggerla lì.
3. Scrivere la regola generale e il suo perché, non il racconto del singolo caso. Modificare o togliere una regola esistente è meglio che aggiungerne una simile.
4. Non toccare le skill esterne, copiate a revisione fissa: la correzione va nella skill `turbopdf-*` più vicina, che prevale.
5. Annotare la modifica in `docs/LEZIONI.md` (data, problema, causa, skill aggiornata) e dirla all'utente. Se nessuna skill andava cambiata, dire anche questo.
