# turboPDF come componente di rustyfiles

Pronto nel programma: accetta `--theme`, `--lang` e argomenti sconosciuti, segue `look.json` mentre gira (tema, colori, accento, carattere, dimensione, materiale, lingua), non parte con Windows, non si aggiorna da solo, si toglie da solo con `--disinstalla`.

Manca, e dipende da chi pubblica:

1. Pubblicare il codice in un repository proprio.
2. Creare un tag `vX.Y.Z`: `.github/workflows/release.yml` prepara l'archivio e lo allega alla release. Il flusso non è mai stato eseguito.
3. Compilare `voce.json` con indirizzo, SHA-256 e dimensione dell'archivio prodotto dal flusso, non di quello locale.
4. Provarlo con una copia di prova di rustyfiles (`RUSTYFILES_ADDONS_MANIFEST`, `RUSTYFILES_CONFIG_DIR`, `RUSTYFILES_MULTI_INSTANCE=1`) e aprire la richiesta di aggiunta.
