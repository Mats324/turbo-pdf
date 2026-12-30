<p align="center"><img src="crates/app/assets/turbopdf-256.png" width="96" alt=""></p>
<h1 align="center">turboPDF</h1>
<p align="center">Leggere, modificare, convertire e firmare PDF su Windows. Nativo, in Rust, senza account e senza telemetria.</p>

![Un paragrafo modificato direttamente sulla pagina](docs/immagini/scrivi.png)

> **Stato: 0.1.1, in sviluppo.** Provato su un solo PC con Windows 11. Il programma non è firmato, e non è mai stato provato con un lettore di schermo vero né con Adobe Acrobat. Cosa c'è e cosa manca, voce per voce: [docs/CONFRONTO.md](docs/CONFRONTO.md).

## Cosa fa

- **Organizza**: schede fra finestre, fino a quattro aree, pannelli ancorabili, [ambienti di lavoro](docs/FINESTRE.md).
- **Legge**: indice, ricerca, vista doppia, presentazione, lettura ad alta voce.
- **Commenta**: evidenziazioni, note, forme, disegno, timbri, misure.
- **Modifica**: testo direttamente sulla pagina (carattere, corpo, colore, posizione), immagini, pagine, filigrane, numeri, allegati, segnalibri.
- **Converte**: da e verso Word, Excel, PowerPoint, HTML, Markdown; EPUB, PDF/A-2b, OCR.
- **Protegge**: password AES-256 e censura che toglie davvero il contenuto, poi rilegge il file per controllare.
- **Firma**: a mano o con certificato, e verifica le firme degli altri.
- **Controlla**: accessibilità PDF/UA, ortografia, pagine e frasi ripetute, confronto di versioni.

Tutto funziona sul PC. La rete serve solo all'assistente facoltativo, spento in partenza, alla marca temporale e ai collegamenti che apri tu.

![Barra compatta: il comando sotto il puntatore cresce e mostra il nome](docs/immagini/commenta.png)

## Non perde il lavoro

Dopo un blocco, uno spegnimento o una chiusura tornano finestre, schede, punto di lettura e modifiche non salvate. Un documento non resta mai scritto a metà. Prove e limiti: [docs/AFFIDABILITA.md](docs/AFFIDABILITA.md).

![Il lavoro non salvato torna dopo un blocco](docs/immagini/ripreso.png)

## Si adatta

![Pagina Personalizza](docs/immagini/personalizza.png)

Aree, barre, scorciatoie, colori, densità e testi fino al 200% si cambiano da **Personalizza** (`Ctrl+,`). `Ctrl+K` trova ogni comando, `F1` spiega l'area in cui sei.

## Scaricare

L'archivio per Windows sta in [Releases](https://github.com/Mats324/turbo-pdf/releases/latest). Estrai tutto, poi avvia `Installa.cmd`, oppure `turboPDF.exe` senza installare. Nelle note di ogni versione c'è come controllare che il file sia quello costruito da questo codice.

## Compilare

Servono Windows 10 o 11 a 64 bit, [Rust](https://rustup.rs) 1.101 o successivo, gli strumenti C++ di Visual Studio con l'SDK di Windows e PowerShell 7. PDFium è già in `third_party/`.

Gli script lavorano da `C:\turbopdf`. Se hai clonato altrove, crea un collegamento dalla cartella del repository:

```powershell
New-Item -ItemType Junction C:\turbopdf -Target (Get-Location)
```

```powershell
C:\turbopdf\build.ps1 -Release -App
```

Gli eseguibili finiscono in `C:\turbopdf-target\main\release`. Per l'archivio da distribuire: `C:\turbopdf\pacchetto.ps1`.

## Riga di comando

```powershell
turbopdf-cli comprimi relazione.pdf --in risultati --livello medio
```

Tutti i comandi: `turbopdf-cli aiuto`.

## Struttura

| Cartella | Contiene |
|---|---|
| `crates/` | Il programma, in tredici parti ([mappa](docs/ARCHITETTURA.md)) |
| `docs/` | Documentazione ([indice](docs/README.md)) |
| `tools/` | Prove sulla finestra vera, fluidità, firme, PDF/UA |
| `packaging/` | Installazione e componente per rustyfiles |
| `vendor/`, `third_party/` | Codice e librerie di altri |
| `spikes/` | Prove di fattibilità iniziali, non usate dal programma |
| `.claude/` | Regole per gli assistenti di programmazione |

Per partecipare: [CONTRIBUTING.md](CONTRIBUTING.md). Per un problema di sicurezza: [SECURITY.md](SECURITY.md).

## Licenza

[Apache-2.0](LICENSE), copyright 2026 Gli autori di turboPDF. Puoi usare, modificare e distribuire turboPDF, anche a pagamento, se conservi licenza e avvisi ([NOTICE](NOTICE)) e segnali i file che hai cambiato. Il programma è fornito senza garanzie, e la licenza non concede l'uso del nome per versioni tue.

I componenti di altri mantengono le loro licenze: `third_party/`, `vendor/`, le skill esterne in `.claude/skills/` e il file `LICENZE.txt` di ogni archivio.
