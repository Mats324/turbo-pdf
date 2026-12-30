# Confronto con cinque strumenti PDF professionali

28 dicembre 2026. Strumenti: **A** Adobe Acrobat Pro, **F** Foxit PDF Editor, **N** Nitro PDF Pro, **T** Tungsten Power PDF Advanced 5, **W** Wondershare PDFelement.

Le loro funzioni vengono da pagine e schede pubblicate dai produttori, non da prove: i programmi non sono stati installati. Una lettera mancante significa «non trovata in quelle pagine», non «assente». La pagina delle novità di Acrobat non era leggibile; la scheda di Tungsten è della versione 5. Le qualità a confronto (resa, velocità) **non sono state misurate sui loro programmi**.

Stato in turboPDF: ✅ c'è e l'esito è stato controllato · 🟡 c'è, con limiti o prova parziale · ❌ manca · ➖ scelto di non farlo.

## Lettura e revisione

| Funzione | Chi l'ha | turboPDF | Note |
|---|---|---|---|
| Schede, miniature, zoom, vista doppia | A F N T W | ✅ | **Nuovo**: fino a quattro aree, più viste dello stesso PDF, pannelli ancorabili, ambienti di lavoro ([FINESTRE.md](FINESTRE.md)) |
| Ricerca nel documento | A F N T W | ✅ | 492 pagine in 2,8 s |
| Ricerca per schemi (IBAN, email, telefoni) | F N T | 🟡 | Solo per la censura |
| Lettura ad alta voce | F, T in MP3 | 🟡 | **Nuova.** Voci di Windows, senza rete |
| Evidenzia, note, forme, disegno, timbri | A F N T W | ✅ | Colore modificabile anche dopo: **nuovo** |
| Fumetto, nuvola, poligono, gomma | T W, F in parte | ❌ | |
| Misure di distanza e area | F T | ✅ | Con scala |
| Elenco commenti esportabile | F in Word | ✅ | **Nuovo.** CSV |
| Migrazione commenti fra file | T | ❌ | |
| Confronto di versioni | A F N T | ✅ | Testo e aspetto |
| Revisione condivisa in tempo reale | A F N T | ➖ | Richiede un servizio e un account |

## Modifica e pagine

| Funzione | Chi l'ha | turboPDF | Note |
|---|---|---|---|
| Testo e immagini | A F N T W | 🟡 | **Nuovo:** si scrive sulla pagina, con carattere, corpo, colore, allineamento, spostamento e larghezza. L'aspetto vale per il paragrafo, non per una parola sola |
| Cerca e sostituisci | W | ✅ | **Nuovo.** 28 sostituzioni su 28 in un articolo di 15 pagine. Se il paragrafo si reimpagina, una parola con trattino spezzata a fine riga può perderlo («sequence-aligned») |
| Ortografia | F T W | 🟡 | **Nuovo.** Dizionari di Windows; si corregge dall'elenco, non mentre si scrive |
| Allineare, raggruppare, trasparenza degli oggetti | T W | ❌ | |
| Unisci, dividi, estrai, ordina, ruota, ritaglia | A F N T W | ✅ | |
| Dividi per peso del file o pagine vuote | T | ❌ | |
| Segnalibri: aggiungi, rinomina, elimina | F T W | ✅ | **Nuovo** |
| Indice creato dai titoli | F con IA | 🟡 | **Nuovo**, senza rete. Buono su un articolo, da controllare su impaginati complessi |
| Allegati | T W | ✅ | **Nuovo** |
| Livelli: mostra e nascondi | T | 🟡 | **Nuovo.** Provato su un file costruito, non su una tavola CAD |
| Proprietà del documento | T W | ✅ | **Nuovo**, con XMP allineato |
| Filigrana, sfondo, intestazioni, numeri, Bates | F N T W | ✅ | |
| Etichette di pagina, sostituzione di pagine | T W | ❌ | |
| Audio, video, portfolio | F T | ❌ | |
| Pagine doppie e frasi ripetute | nessuno lo dichiara | ✅ | **Nuovo**, sul PC |
| Tipo di documento riconosciuto | nessuno lo dichiara | 🟡 | **Nuovo**, dalle parole tipiche: otto tipi, italiano e inglese |

## Creazione, conversione, OCR

| Funzione | Chi l'ha | turboPDF | Note |
|---|---|---|---|
| Da Office, immagini, HTML | A F N T W | ✅ | Per Office serve Office o LibreOffice |
| Verso Word, Excel, PowerPoint, immagini, HTML | A F N T W | 🟡 | Il testo si reimpagina: le colonne non restano |
| EPUB, Markdown, CSV | W in parte | ✅ | |
| Stampante virtuale, scanner | F T W | ❌ | La stampante richiede un driver firmato |
| Componenti per Office, Outlook, browser | A F T W | ❌ | |
| OCR ricercabile e modificabile | A F N T W | 🟡 | Motore di Windows: solo le lingue installate |
| Correzione delle parole dubbie | F T | ❌ | |
| PDF/A | F T W | ✅ | 2b, controllato con veraPDF. Mancano 1, 3 e 4 |
| PDF/X e controllo di prestampa | A F | ❌ | |

## Moduli, sicurezza, firme

| Funzione | Chi l'ha | turboPDF | Note |
|---|---|---|---|
| Compila, crea e riconosci campi | A F N T W | ✅ | |
| Importa ed esporta dati | N W | ✅ | CSV |
| Calcoli, JavaScript, XFA dinamici | F T W | ❌ | |
| Password e permessi AES-256 | A F N T W | ✅ | |
| Censura verificata dopo la scrittura | nessuno lo dichiara | ✅ | Un secondo motore rilegge il file |
| Censura con riconoscimento di dati personali | A F N con IA | 🟡 | Per forma e cifre di controllo, senza rete |
| Firma con certificato e verifica | F N T W | 🟡 | Valida per pyHanko; Acrobat non provato |
| Elenco europeo dei certificati affidabili | T | ❌ | |
| Raccolta di firme a distanza | A F N T W | ➖ | Richiede un servizio |

## Accessibilità, automazione, azienda

| Funzione | Chi l'ha | turboPDF | Note |
|---|---|---|---|
| Controllo di accessibilità | F T | ✅ | **Nuovo.** Dieci controlli con il rimedio accanto, e il documento come lo sente chi ascolta |
| Struttura automatica per lettori di schermo | A T | 🟡 | **Nuovo.** Titoli, paragrafi, elenchi, tabelle, figure, collegamenti, campi. Controllata con veraPDF; mai provata con un lettore di schermo vero |
| Lavori su molti file | A F T W | ✅ | |
| Più operazioni in sequenza | A F T | 🟡 | **Nuovo**: fino a tre dalla finestra, senza limite da riga di comando. Non si salvano ancora con un nome |
| Cartelle sorvegliate | T | ❌ | |
| Riga di comando completa | nessuno la dichiara | ✅ | |
| Recupero dopo un blocco, ripresa di finestre e schede | non dichiarato | ✅ | **Nuovo.** Prove e limiti in `AFFIDABILITA.md` |
| Assistente IA | A F N W | 🟡 | Facoltativo; nessuna risposta vera provata |
| Archivi documentali, AD RMS, console, accesso unico | A F N T | ➖ | Infrastruttura aziendale, non funzioni PDF |

## PDF/UA: esito dei controlli

veraPDF, profilo `ua1`, dopo «Rendi accessibile». Testo estratto uguale in tutti salvo una correzione: «©» prima illeggibile in due file dello stesso articolo. Disegno delle prime otto pagine uguale in tutti salvo due versioni di uno stesso articolo, che usavano un carattere non incorporato e ora lo contengono.

| Documento | Esito |
|---|---|
| Scansione con OCR | Conforme alle regole automatiche |
| Scheda Tungsten | Mancano le descrizioni di 4 figure |
| Codice federale, 753 pagine, 14 s | Mancano 4 descrizioni e l'etichetta di un campo |
| Articolo arXiv | Mancano 3 descrizioni; un carattere matematico senza Unicode |
| Articolo TraceMonkey | Manca 1 descrizione; un carattere dentro una figura senza Unicode |

Le descrizioni le scrive una persona: turboPDF le chiede e propone solo la didascalia dell'autore. PDF/UA-2 non è prodotto. veraPDF controlla solo ciò che una macchina può controllare.

## Cosa fare prima

1. Prova con NVDA e Assistente vocale, sul programma e sui PDF prodotti.
2. Aspetto diverso per una parola dentro il paragrafo.
3. Correzione delle parole dubbie dell'OCR e secondo motore.
4. Sequenze salvate con nome e cartelle sorvegliate.
5. Scanner; poi PDF/A-3, PDF/X e PDF/UA-2.

## Fonti

[Foxit](https://www.foxit.com/pdf-editor/pricing/) · [Adobe, versioni](https://www.adobe.com/acrobat/pricing/compare-versions.html) · [Adobe, funzioni](https://www.adobe.com/acrobat/features.html) · [Nitro](https://www.gonitro.com/pricing) · [Tungsten, scheda 5](https://www.terc.hu/ckfinder/files/TUNGSTEN-comparision-ppdf5-standard-vs-advanced.pdf) · [PDFelement](https://pdf.wondershare.com/tech-spec.html)
