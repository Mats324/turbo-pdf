# Fase 0: esiti

28 dicembre 2026. Ryzen 7 5700U, 16 GB, Radeon integrata e RTX 3050, schermo a circa 144 Hz, alimentazione collegata, Rust 1.101, PDFium 8230. Build release. **Il PC era in uso durante le misure**: i valori peggiori comprendono il disturbo di altri programmi, e le ripetizioni sono meno delle 10 previste per dichiarare un budget raggiunto.

| Prova | Esito |
|---|---|
| A. Interfaccia e vetro | **Riuscita**, con una modifica a gpui-component |
| B. 1000 pagine fluide | **Riuscita** per la CPU del thread UI; memoria oltre l'obiettivo |
| C. Salvataggio su file firmato | **Riuscita** |
| D. Cambiare una parola | **Riuscita a metà**: tecnica valida, impaginazione della riga da fare |

La scelta tecnica è confermata. Nessun risultato obbliga a cambiare linguaggio, motore o interfaccia.

## A. Interfaccia e vetro

GPUI 0.3, gpui-kit 1.2, fork `rf-gpui` e `rf-glass` convivono nella stessa finestra. Il motore del vetro arriva a `Running` e da fermo smette di disegnare.

- `gpui-component` 1.2 non compila con il fork: una riga (`FontFeatures`) usa un campo che lì è privato. Copia corretta in `vendor/`.
- Con Mica il titolo scuro è illeggibile se Windows è in tema scuro e l'app in tema chiaro.
- Non provati: GPUI ufficiale senza fork (il conflitto è documentato nel fork e visibile nel sorgente), vetro interno sopra la pagina, Windows 10.

![Vetro, Mica, solido](fase0/vetro-mica-solido.png)

## B. Scorrimento di 1245 pagine

| Misura | Risultato | Obiettivo |
|---|---|---|
| CPU del thread UI per fotogramma, mediana | 0,9–1,7 ms | |
| CPU del thread UI, p99 (corse complete senza tetto alle texture) | 1,4–8,7 ms | < 8 ms: superato in 1 fase su 28 |
| Intervallo fra fotogrammi, mediana | circa 7 ms di solito, fino a 12 ms nelle corse più disturbate | |
| Intervallo, p99 | 8–38 ms | |
| Primo tassello, 1245 pagine (10 MB), avvio del worker compreso | 68–142 ms; 558 ms al primissimo avvio | < 200 ms ad app aperta |
| Primo tassello, file da 500 MB | 43 ms | < 200 ms |
| Memoria: app + 3 worker, durante lo scorrimento | circa 300 + 80–100 MB | < 200 MB a riposo (non misurato) |

- Pagine bianche: 3–4 fotogrammi all'apertura, poi nessuna, anche a 120.000 px al secondo, grazie alle miniature di tutto il documento pronte in 2–4 s.
- Worker uccisi durante il lavoro: 2 su 4, tutti i 1440 tasselli completati.
- Più di 4 worker non aiutano. Fra 2 e 4 il guadagno varia con il carico del PC.
- Con immagini grandi 3 worker arrivano a circa 1 GB: ognuno tiene aperte 8 pagine, immagini decodificate comprese.
- Non provati: isolamento con privilegi ridotti, zoom, moduli, tavole A0.

## C. Salvataggio incrementale

Evidenziazione aggiunta a quattro PDF firmati e a uno certificato che ammette annotazioni. Dopo il salvataggio la firma è risultata integra e valida in tutti e cinque. Riscrivendo tutto il file la firma si rompe, come previsto. Un documento certificato "nessuna modifica" viene rifiutato.

- Tempo: 6–21 ms per modifica e salvataggio.
- `qpdf` non trova problemi in quattro file su cinque. Per FIPS 197 dà avvisi sui campi modulo già presenti nel file di partenza.
- pyHanko non sa giudicare le annotazioni come modifica ammessa: dà lo stesso responso anche a un'annotazione scritta da pyHanko stesso.
- L'analisi delle differenze di pyHanko non finisce nei tempi su NIST (492 pagine) e FIPS 197: lì sono verificate solo integrità e validità.
- **Da provare**: Adobe Acrobat.
- File da 500 MB: caricamento 0,2 s, salvataggio 1,1 s, ma quasi 1 GB di RAM.

## D. Cambio di una parola

Dieci modifiche su cinque PDF reali di produttori diversi (Type 1, TrueType, CID). In tutte: il testo estratto è giusto, `qpdf` non segnala nulla, l'anteprima a pagina singola è identica al file intero e pronta in 3–37 ms. In nove casi cambia solo la parola; in uno (IRS 17, font di riserva) si sposta leggermente anche il resto della riga.

Guardando le immagini, però, restano tre difetti:

1. Una parola più larga si attacca o si sovrappone alla successiva; una più stretta lascia un vuoto. Serve reimpaginare la riga, poi il paragrafo.
2. Il font di riserva era scelto a mano: peso e stile non corrispondono.
3. Cercare i glifi già usati richiede di leggere tutto il documento: fino a 1,8 s su 492 pagine. Va fatto una volta, in secondo piano.

Una parola divisa fra più operatori non è ancora gestita.

![Prima e dopo](fase0/testo-prima-dopo.png)

## Conseguenze sul progetto

- Si lavora dal percorso `C:\turbopdf`, collegamento alla cartella vera.
- Il worker chiama PDFium direttamente: `pdfium-render` a tasselli esclude i campi dei moduli.
- Prima della fase 1: ridurre la memoria e ripetere le misure a PC libero.
- La fase 3 comincia dalla reimpaginazione della riga.

Codice in `spikes/`: serve da riferimento, non è la base del prodotto. Compilare con `spikes/build.ps1`.
