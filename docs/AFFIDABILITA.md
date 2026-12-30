# Affidabilità: cosa succede quando qualcosa va storto

Regola: nessuna chiusura, voluta o no, porta via il lavoro, e nessun documento resta scritto a metà.

## In breve

| Imprevisto | Cosa trovi dopo | Come è stato controllato |
|---|---|---|
| Il programma si blocca o viene terminato | Finestre, schede e modifiche come 1–3 secondi prima | Processo ucciso, poi riavvio |
| Windows si spegne o si riavvia | Le modifiche fatte fino a quel momento | Messaggio di fine sessione inviato alla finestra; non provato un riavvio vero |
| Chiudi con modifiche non salvate | Scegli: salva tutto, riprendi la prossima volta, scarta | Tutte e tre le strade |
| Chiudi una di più finestre | Si riapre con `Ctrl+Maiusc+T`, anche dopo un riavvio | Finestra vera |
| Stacchi uno schermo | Le finestre rientrano, e tornano al loro posto ricollegandolo | Regola nei test; non provato con uno schermo vero |
| Chiudi mentre scrivi in un campo | Il testo conta come modifica | Modulo vero |
| Si interrompe un salvataggio | Il file di prima oppure quello nuovo, interi | 24 salvataggi, 21 uccisi in momenti diversi |
| Un altro programma cambia il file | turboPDF non lo sovrascrive; «Salva con nome» funziona | Test automatico |
| Il file sparisce, o il suo disco si stacca | Le modifiche restano aperte; «Salva con nome» | File tolti fra due avvii |
| Il file delle preferenze si rovina | Tornano le scelte precedenti; quello rotto si conserva | File riempito di zeri |
| La copia di recupero non si può scrivere | Un avviso, e si continua a lavorare | Cartella resa inutilizzabile |
| Un'operazione ha un difetto | Un messaggio; il documento resta com'era | Test automatico |
| Un PDF fa cadere il motore di disegno | Si riavvia da solo, l'app resta aperta | Processi uccisi durante il lavoro |
| Un documento blocca ogni avvio | Dopo due avvii interrotti turboPDF chiede prima di riaprire | Tre blocchi di fila |

## Dove stanno le cose

In `%APPDATA%\turboPDF`:

| File | Contiene |
|---|---|
| `settings.json`, `settings.prima.json` | Preferenze e versione precedente |
| `session.json` | Finestre, schede, punto di lettura, pannelli, aree segnate per la censura, ultime 25 chiusure |
| `recupero\` | Copie dei documenti modificati e non salvati. Spariscono salvando o scartando |
| `recupero\illeggibili\` | Copie che non si aprono, conservate |
| `errori.txt` | Difetti del programma. Resta sul PC |

Le copie di un documento protetto da password sono cifrate con la stessa protezione. Le altre sono leggibili da chi usa il tuo profilo di Windows, come i documenti da cui vengono.

## Come funziona

1. **Copia di recupero.** Ogni secondo si guarda quali documenti sono cambiati. La copia si scrive fuori dall'interfaccia; se è lenta si fa più di rado, così non occupa più di un decimo del tempo. Quando si può è l'originale con le modifiche in coda: una firma digitale resta valida.
2. **Ripresa.** Si caricano subito la scheda in vista e quelle con modifiche; le altre quando le si apre. La scheda si riapre dalla copia, con il nome e il posto dell'originale, e resta «da salvare». Si salva sopra l'originale solo se questo non è cambiato.
3. **Scrittura.** Ogni file nasce accanto a quello vecchio, arriva su disco, viene riletto (se è un PDF) e solo allora prende il suo posto.
4. **Ordine.** Preferenze, sessione e copie passano da una sola fila. Alla chiusura il programma aspetta che sia vuota.

## Limiti

- Dopo una ripresa non si può annullare ciò che si era fatto prima del blocco.
- Un campo o una finestra di dialogo in cui si sta scrivendo entra nella copia solo quando si conferma. Il testo lungo di una finestra di dialogo chiusa per sbaglio torna riaprendola, finché il programma resta aperto.
- Una password tolta e non ancora salvata va tolta di nuovo dopo un blocco.
- Un salvataggio ucciso può lasciare accanto al documento un file nascosto `.nome.pdf.numero.tmp`: lo toglie il primo salvataggio successivo, dopo dieci minuti.
- La conversazione con l'assistente non si conserva, per riservatezza.
- Non provati: interruzione di corrente vera, disco pieno, cartelle di rete lente.

## Ripetere le prove

```powershell
python tools\imprevisti.py <cartella con turboPDF.exe> <pdf di prova> <cartella di lavoro>
```

Avvia copie proprie con preferenze proprie e ferma solo quelle.
