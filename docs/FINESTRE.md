# Schede, finestre, aree, pannelli, ambienti

Tutto si trova nel menu accanto al «+» delle schede, con il tasto destro su una scheda e con `Ctrl+K`.

## In breve

| Voglio | Come |
|---|---|
| Riordinare una scheda | Trascinarla, o `Ctrl+Maiusc+Pag↑/↓` |
| Farne una finestra | Trascinarla fuori, o `Ctrl+Maiusc+N` |
| Passarla a un'altra finestra | Trascinarla sulle sue schede, o tasto destro |
| Vedere più documenti insieme | Trascinarla sulla pagina, o `Ctrl+Maiusc+D`; fino a quattro aree |
| Vedere due punti dello stesso PDF | «Duplica» |
| Proteggerla dalla chiusura | «Blocca all'inizio» |
| Riaprire ciò che ho chiuso | `Ctrl+Maiusc+T`, anche dopo un riavvio |
| Trovare una scheda | `Ctrl+Maiusc+A`: tutte le finestre, i preferiti, le chiuse |
| Tenere un PDF davanti agli altri programmi | «Finestra flottante» |
| Spostare un pannello | Trascinare la sua icona: ai lati, in basso, o sulla pagina per staccarlo |
| Cambiare lavoro | `Ctrl+Maiusc+E`: ambienti di lavoro |
| Vedere quali finestre sono aperte | Menu delle schede, «Finestre aperte»; `Ctrl+F6` passa alla successiva |
| Cambiare una scorciatoia | «Personalizza» (`Ctrl+,`), anche per questi comandi |
| Chiudere tutto e ritrovarlo | `Ctrl+Q` |

## Come funziona

**Vita di una scheda** (`doc.rs`, `Load`). Una scheda esiste subito, con nome e posto. Il PDF si legge solo quando la si guarda, se sta in un'area o se ha modifiche da riprendere. Dopo 20 secondi fuori vista restituisce i tasselli grandi; dopo un minuto, se non è fra le ultime sette guardate, o dopo dieci, torna a dormire. Mai se c'è qualcosa da perdere: modifiche, annulla, password, ricerca, firma pronta, assistente.

**Più viste dello stesso documento.** Condividono il thread di modifica: ogni operazione arriva a tutte. Una sola tiene la copia di recupero. Chiuderne una non chiede nulla finché ne resta un'altra.

**Aree** (`core/board.rs`, `app/board.rs`). Da due a quattro, in colonne, righe o griglia. Scorrimento e ingrandimento si possono legare. Le aree seguono le loro schede: con un'altra davanti si nascondono, poi tornano.

**Pannelli** (`core/dock.rs`, `app/dock.rs`). Sei, in gruppi a schede su tre lati o staccati. Ogni lato può ridursi a una fila di icone. La disposizione è di ogni finestra.

**Schermi** (`windows.rs`). Ogni secondo si confrontano gli schermi collegati. Se uno sparisce, le finestre rimaste fuori rientrano; quando torna, riprendono il loro posto.

**Ambienti** (`spaces.rs`). Finestre, schede, aree e pannelli con un nome. Quello in uso si aggiorna da solo quando lo si lascia. Senza documenti sono una disposizione, che si applica a ciò che è aperto. Cinque modelli di partenza.

## Misure

29 dicembre 2026, compilazione di rilascio, 40 PDF di 60 pagine quasi vuote, una sola esecuzione. Memoria privata del programma e dei suoi motori.

| Momento | A riposo (predefinito) | Tenendole tutte |
|---|---|---|
| Sessione riaperta | 83 MB | 83 MB |
| Dopo averle guardate tutte | 416 MB | 706 MB |
| 90 secondi dopo | 200 MB | 706 MB |

Documenti veri pesano di più. Scorrimento di un documento di prova: 150 fotogrammi al secondo con l'aspetto pieno, 132 con il vetro; comporre la finestra costa 0,7 ms, come prima.

Le schede nascoste di una finestra tengono insieme al massimo circa 256 MB di immagini: oltre, le restituiscono al controllo successivo, ogni cinque secondi. Il limite di 160 MB di quelle in vista si divide fra le aree. `tools/chiuse.py` controlla che aprire e chiudere schede non faccia crescere la memoria: tre giri da dieci, ferma dal secondo.

Salvare, estrarre, unire, esportare o firmare sopra un file aperto in un'altra scheda viene rifiutato con un avviso (`may_write`).

## Pannelli sospesi e barra di scorrimento

- Colonna, barre e pannelli stanno sospesi sopra il piano delle pagine, in ogni materiale. Sono alti quanto ciò che contengono; le miniature si fermano al 72% dello spazio.
- Il fondo di un pannello di lato si trascina per sceglierne l'altezza (`left_height`, `right_height`); con un doppio clic torna quella che serve. Da tastiera: frecce su e giù.
- Un lato compresso, nascosto o senza posto lascia una fila di icone: la prima lo riapre, le altre aprono quel pannello.
- La barra a destra delle pagine si trascina, o si preme dove si vuole arrivare, e dice la pagina. In presentazione non c'è. «Indietro» torna a dove si era.

## Adattarsi allo spazio

Un solo calcolo (`core/adapt.rs`) decide per titolo, colonna, barra e pannelli. Misura in rem: con testi più grandi la stessa finestra è più stretta. Nessun altro file decide per larghezza ciò che sta attorno alla pagina.

Quando lo spazio cala si cede in quest'ordine, e allargando tutto torna com'era:

1. I pannelli si stringono fino al minimo leggibile.
2. Se accanto a loro la pagina avrebbe meno di 36 rem, ne resta uno, l'ultimo aperto; poi nessuno. Quelli senza posto diventano cassetti: una fila di icone, e un clic li apre sopra la pagina. Si chiudono con Esc, con un clic fuori o sulla stessa icona.
3. Sotto 30 rem di pagina anche le file di icone vanno via: due richiami ai lati della barra.
4. Sotto 34 rem di finestra, o 24 di altezza, la colonna delle aree diventa un menu in alto a sinistra.

La barra dei comandi sta sempre su una riga: prima perde i nomi, poi stringe un po' i pulsanti, poi raccoglie gli ultimi in «Altri comandi». Lo strumento in uso resta in vista. Il titolo riduce la ricerca a un'icona, poi raccoglie i comandi meno usati in «Altro». Due aree affiancate troppo strette diventano righe. Finestra minima: 480 × 400.

## Limiti

- Fuori dalla finestra la scheda trascinata non si vede: il disegno del trascinamento appartiene alla finestra di partenza. Il rilascio funziona.
- I pannelli staccati stanno dentro la finestra, non sullo schermo.
- Le aree segnate per la censura sono di ogni vista, non del documento.
- Con due viste aperte, chiudendo la finestra si salva una volta sola.
- Spostando una scheda in un'altra finestra si perde la conversazione con l'assistente.
- Una scheda messa a dormire dimentica la cronologia di «Torna dov'eri».

## Ripetere le prove

```powershell
python tools\schede.py <cartella con turboPDF.exe> - <cartella di lavoro> [prova...]
```

```powershell
python tools\memoria.py <cartella con turboPDF.exe> <cartella di lavoro>
```

```powershell
python tools\adatta.py <cartella con turboPDF.exe> - <cartella di lavoro> [testo in %]
```

Le prove usano la tastiera del sistema: una alla volta, mai due insieme.
