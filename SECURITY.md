# Sicurezza

Un PDF è un file che arriva da altri: turboPDF lo tratta come ostile. Lo legge un processo a parte, con memoria limitata, che può leggere i file ma non scrivere fra quelli dell'utente; gli script nei PDF non si eseguono, gli allegati si salvano soltanto, la destinazione dei collegamenti si mostra prima di aprirli.

## Segnalare un problema

Usa «Report a vulnerability» nella scheda **Security** del repository: la segnalazione resta riservata. Non allegare documenti riservati.

## Cosa interessa di più

- Un PDF che esegue codice o scrive fuori dal file scelto.
- Contenuto ancora leggibile dopo una censura.
- Una firma alterata che risulta integra.
- Dati che lasciano il PC senza un'azione dell'utente.

## Come è protetto il repository

1. **Nessun segreto**: ricerca automatica di chiavi, con blocco dell'invio.
2. **Dipendenze controllate**: versioni fissate, falle note, licenze e provenienza verificate a ogni modifica e ogni settimana (`deny.toml`). La libreria PDFium inclusa si confronta con quella pubblicata.
3. **Codice analizzato** con CodeQL.
4. **Automazioni ridotte al minimo**: sola lettura, azioni fissate a una revisione, ramo principale protetto.
5. **Versioni verificabili**: SHA-256 e attestazione di provenienza per ogni archivio pubblicato.

## Limiti noti

- I file di Office si convertono con Word, Excel, PowerPoint o LibreOffice, a macro disattivate: ciò che quei programmi caricano da un documento altrui, per esempio immagini o modelli collegati, dipende da loro.
- Al processo che legge i PDF la rete non è vietata dal sistema.
- Il programma non è firmato: controlla lo SHA-256 dell'archivio.

## Che cosa resta su questo PC

In `%APPDATA%\turboPDF`: preferenze, elenco dei documenti aperti e copie del lavoro non salvato, che spariscono dopo il salvataggio. «Non ricordare i documenti», in Personalizza, toglie l'elenco. Windows tiene per conto suo i file usati di recente.

Un commento contiene il nome scritto in «Lingua e nome», se c'è. Le proprietà del documento originale restano nel file.

## Dati e rete

Nessuna telemetria. La rete si usa solo per l'assistente, se acceso e a ogni domanda; per la marca temporale, se indicata; per aprire un collegamento. La chiave dell'assistente sta nelle credenziali di Windows.
