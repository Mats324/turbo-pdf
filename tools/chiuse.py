"""Chiudere le schede restituisce la memoria? Apre, guarda e chiude molte volte gli stessi PDF, e dice quanta ne resta dopo ogni giro. Se cresce a ogni giro, qualcosa non viene restituito.
Uso: chiuse.py <cartella con turboPDF.exe> <cartella di lavoro> [giri, 6] [solid | mica | glass]   Circa un minuto. Solo con una compilazione -Release i numeri si possono dichiarare."""
import json, pathlib, sys, time
GIRI = int(sys.argv[3]) if len(sys.argv) > 3 else 6
P = pathlib.Path(__file__).with_name("memoria.py").absolute()
look = sys.argv[4] if len(sys.argv) > 4 else "solid"
sys.argv = [sys.argv[0], sys.argv[1], sys.argv[2], "10"]
exec(P.read_text(encoding="utf-8").split("def run")[0].replace("Path(__file__)", f"Path({str(P)!r})"))

def gpu(a):
    """Memoria grafica del programma, in MB, come la conta Windows."""
    c = f"((Get-Counter '\\GPU Process Memory(pid_{a.p.pid}_*)\\Total Committed').CounterSamples | Measure-Object CookedValue -Sum).Sum/1MB"
    return round(float(subprocess.run(["pwsh", "-NoProfile", "-c", c], capture_output=True, text=True).stdout.strip().replace(",", ".") or 0))

a = Tabs("chiuse"); d = []
for i in range(10): f = a.dir / f"doc{i:02}.pdf"; make(f, f"Documento {i}", 60); d.append(str(f))
(a.cfg / "settings.json").write_text(json.dumps({"welcomed": True, "theme": "light", "material": look}))
(a.cfg / "session.json").write_text(json.dumps({"starts": 0, "windows": [{"bounds": [60, 60, 1200, 800], "active": 0, "mode": 0, "tabs": [{"path": str(p), "fit": 1} for p in [a.docs[0], *d]]}]}), encoding="utf-8")
a.open(wait=4); say = lambda k: print(f"{k}: finestra {used(a)[0]} MB, scheda grafica {gpu(a)} MB", flush=True)
say("prima")
for g_ in range(GIRI):
    for _ in d: a.key("ctrl+tab"); time.sleep(.35)
    a.shot().save(a.dir / f"giro{g_ + 1}.png")
    for _ in d: a.key("ctrl+w"); time.sleep(.15)
    time.sleep(1); say(f"giro {g_ + 1}")
    if g_ + 1 < GIRI:
        for _ in d: a.key("ctrl+shift+t"); time.sleep(.15)
        n = len(a.order()[0])
        # senza schede riaperte la misura non direbbe nulla
        if n != 11: sys.exit(f"schede riaperte: {n - 1} su 10")
a.kill()
