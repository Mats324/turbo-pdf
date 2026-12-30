#!/usr/bin/env bash
# Struttura PDF/UA: testo e disegno devono restare uguali, veraPDF dice cosa manca.
# Uso: VERAPDF=<cartella con bin/*.jar> pdfua.sh <cartella dei risultati> <lingua> file.pdf...
T=${TURBOPDF_CLI:-C:/turbopdf-target/main/release/turbopdf-cli.exe}; O=$1; L=$2; shift 2; mkdir -p "$O"
for f in "$@"; do (
  n=$(basename "$f" .pdf | tr -d ' '); r=$("$T" struttura "$f" --out "$O/$n.pdf" --lingua "$L" --dichiara 2>&1 | head -1); echo "$n: $r"
  [ -f "$O/$n.pdf" ] || exit
  "$T" testo "$f" > "$O/$n.a.txt"; "$T" testo "$O/$n.pdf" > "$O/$n.b.txt"; cmp -s "$O/$n.a.txt" "$O/$n.b.txt" || echo "$n: TESTO DIVERSO"
  "$T" disegna "$f" --in "$O/$n.a" --pagine 1-8 --dpi 50 >/dev/null; "$T" disegna "$O/$n.pdf" --in "$O/$n.b" --pagine 1-8 --dpi 50 >/dev/null; diff -rq "$O/$n.a" "$O/$n.b" >/dev/null || echo "$n: DISEGNO DIVERSO"
) & done; wait
[ -n "$VERAPDF" ] && java -cp "$VERAPDF/bin/*" org.verapdf.apps.GreenfieldCliWrapper --flavour ua1 --format text "$O"/*.pdf
