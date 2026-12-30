"""Quanta memoria usano molte schede sul programma vero: appena riaperte, dopo averle guardate tutte, e dopo un minuto e mezzo di riposo.
Uso: memoria.py <cartella con turboPDF.exe> <cartella di lavoro> [quante, 40]   Dura circa due minuti: il riposo delle schede è a tempo. Solo con una compilazione -Release i numeri si possono dichiarare."""
import json, pathlib, sys, time
N = int(sys.argv[3]) if len(sys.argv) > 3 else 40
P = pathlib.Path(__file__).with_name("schede.py").absolute()
sys.argv = [sys.argv[0], sys.argv[1], "-", sys.argv[2], "nulla"]
exec(P.read_text(encoding="utf-8").split("def ordine")[0].replace("Path(__file__)", f"Path({str(P)!r})"))

def used(a):
    """Memoria privata del programma e dei suoi motori, in MB."""
    c = f"$p=@({a.p.pid})+(Get-CimInstance Win32_Process -Filter 'ParentProcessId={a.p.pid}').ProcessId; Get-Process -Id $p | % {{ $_.ProcessName + ' ' + [int]($_.PrivateMemorySize64/1MB) }}"
    l = [x.split() for x in subprocess.run(["pwsh", "-NoProfile", "-c", c], capture_output=True, text=True).stdout.splitlines() if x.strip()]
    return sum(int(n) for k, n in l if k == "turboPDF"), sum(int(n) for k, n in l if k != "turboPDF")

def run(keep):
    a = Tabs("tutte" if keep else "riposo"); d = []
    for i in range(N): f = a.dir / f"doc{i:02}.pdf"; make(f, f"Documento {i}", 60); d.append(str(f))
    (a.cfg / "settings.json").write_text(json.dumps({"welcomed": True, "theme": "light", "tabs": {"keep": keep}}))
    (a.cfg / "session.json").write_text(json.dumps({"starts": 0, "windows": [{"bounds": [60, 60, 1200, 800], "active": 0, "mode": 0, "tabs": [{"path": p, "fit": 1} for p in d]}]}), encoding="utf-8")
    a.open(wait=4); r = [used(a)]
    for _ in range(N): a.key("ctrl+tab"); time.sleep(.3)
    r.append(used(a)); return a, r

both = [run(False), run(True)]
time.sleep(90)
for (a, r), name in zip(both, ("a riposo", "tenendole tutte")):
    r.append(used(a)); print(f"{N} schede, {name}: " + "; ".join(f"{k} {x + y} MB (finestra {x}, motori {y})" for k, (x, y) in zip(("riaperte", "guardate tutte", "dopo 90 s"), r))); a.kill()
