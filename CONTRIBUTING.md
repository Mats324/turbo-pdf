# Contribuire

## Come arrivano le modifiche

Questa copia pubblica contiene solo l'ultima versione, in un commit unico che si riscrive a ogni aggiornamento. Una proposta si esamina qui, si porta nel codice e compare con la versione successiva, citando chi l'ha scritta. Dopo un aggiornamento conviene clonare di nuovo.

## Preparare

Vedi «Compilare» in [README.md](README.md). Si lavora da `C:\turbopdf`, da PowerShell.

## Prima di proporre una modifica

```powershell
.\build.ps1 -Check -App
```

```powershell
.\build.ps1 -Test -Fast -App
```

- Una modifica visibile si guarda sulla finestra vera: `tools\guida.py`. Poi `tools\comandi.py` preme ogni pulsante e ogni scorciatoia.
- Una modifica ad avvio, apertura, salvataggio o chiusura richiede `tools\imprevisti.py`.
- Un file PDF prodotto si riapre con un secondo programma, per esempio `qpdf --check`.
- Dire che cosa è stato provato e che cosa no.

## Regole del codice

Le cinque regole in [docs/ARCHITETTURA.md](docs/ARCHITETTURA.md) valgono sempre. Inoltre:

- un'operazione nuova nasce in `cos`, `convert`, `ocr` o `sign`, passa da `batch` e `cli`, poi arriva nella finestra;
- ogni testo mostrato è in italiano e in inglese: `t("…", "…")`;
- commenti e messaggi in italiano, nomi nel codice in inglese;
- mai aggiungere documenti personali, chiavi o certificati, neanche come prova.

## Dopo un errore

Chiedersi quale regola lo avrebbe evitato, scriverla nella skill `turbopdf-*` giusta e annotarlo in [docs/LEZIONI.md](docs/LEZIONI.md).

## Licenza dei contributi

Salvo indicazione contraria, ciò che proponi entra sotto la stessa licenza del progetto, Apache-2.0 (articolo 5). Proponi solo codice che hai il diritto di condividere, e nessuna dipendenza solo GPL o AGPL.
