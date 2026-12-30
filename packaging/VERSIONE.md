Lettore, editor e convertitore PDF per Windows 10 e 11 a 64 bit. Senza account e senza telemetria.

**In sviluppo**: provato su un solo PC con Windows 11. Tieni una copia dei documenti importanti.

### Installare
Scarica `turbopdf-VERSIONE-x64.zip`, estrai tutto e avvia `Installa.cmd`, oppure `turboPDF.exe` senza installare. Non servono diritti di amministratore.

Il programma **non è firmato**: Windows può mostrare un avviso. Prima di avviarlo controlla che l'archivio sia quello costruito da questo codice:

```powershell
gh attestation verify turbopdf-VERSIONE-x64.zip -R REPOSITORY
```

Senza `gh`, confronta il risultato con il file `.sha256`:

```powershell
(Get-FileHash turbopdf-VERSIONE-x64.zip).Hash
```

