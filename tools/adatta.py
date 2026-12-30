"""La finestra a molte grandezze: nessun pulsante fuori dal bordo o sopra un altro, barra su una riga, abbastanza spazio alla pagina, ogni pannello raggiungibile.
Uso: adatta.py <cartella con turboPDF.exe> <pdf di prova | -> <cartella di lavoro> [testo in %, 100]   Lascia una fotografia per grandezza."""
import pathlib, sys
HERE = pathlib.Path(__file__).parent
TEXT = int(sys.argv.pop(4)) if len(sys.argv) > 4 else 100
src = (HERE / "schede.py").read_text(encoding="utf-8").split("def ordine")[0]
exec(src.replace("__file__", repr(str(HERE / "schede.py"))))
u.GetDpiForWindow.argtypes = [w.HWND]
SIZES = [(1500, 900), (1240, 800), (1000, 760), (766, 800), (640, 700), (480, 640), (1000, 400), (480, 400)]

a = Tabs(f"adatta{TEXT}"); (a.cfg / "settings.json").write_text(json.dumps({"welcomed": True, "theme": "dark", "text_size": TEXT, "still": True}))
a.open(*a.docs, wait=3.5); k = u.GetDpiForWindow(a.h) / 96
def size(W, H): u.SetWindowPos(w.HWND(a.h), None, 0, 0, int(W * k), int(H * k), 0x16); time.sleep(.9)
def inside(e, r): return e["x"] >= r.left - 2 and e["y"] >= r.top - 2 and e["x"] + e["w"] <= r.right + 2 and e["y"] + e["h"] <= r.bottom + 2
SYSTEM = {"Riduci a icona", "Ingrandisci", "Chiudi", "Minimize", "Maximize", "Close", "Restore", "Ripristina"}
def look(tag, W, H, need=0.55, tall=True):
    r = a.rect(); l = a.items(); a.shot().save(a.dir / f"{tag}.png"); bar = next((e for e in l if e["tipo"] == "ToolBar"), None)
    out = [e["nome"] for e in l if e["tipo"] == "Button" and e["w"] and e["nome"] not in SYSTEM | {"Chiudi scheda"} and not inside({**e, "y": e["y"] if tall else r.top, "h": e["h"] if tall else 0}, r)]
    check(a, f"{tag}: nessun pulsante fuori {out[:4]}", not out)
    if bar:
        row = [e for e in l if e["tipo"] == "Button" and bar["x"] - 1 <= e["x"] and e["x"] + e["w"] <= bar["x"] + bar["w"] + 1 and bar["y"] - 1 <= e["y"] < bar["y"] + bar["h"]]
        check(a, f"{tag}: barra su una riga, {len(row)} comandi", row and len({round(e["y"]) for e in row}) == 1)
        page = a.rect(); wide = page.right - page.left; sides = [e for e in l if e["tipo"] == "Group" and e["y"] > r.top + 40 * k and e["h"] > 60 * k and e["w"] < wide * .6]
        used = sum(e["w"] for e in sides); print(f"      pannelli e colonna {used / wide:.0%}"); check(a, f"{tag}: la pagina ha il suo spazio", used <= wide * (1 - need) + 1)
    return l
for W, H in SIZES:
    size(W, H)
    for m in ("1", "3"):
        a.key("alt+" + m); time.sleep(.5); l = look(f"{W}x{H}-{m}", W, H, .45)
    r = a.rect(); t = next((e for e in l if e["tipo"] == "TabItem" and e["nome"].startswith("c.pdf")), None); plus = next(e for e in l if e["nome"] == "Schede e finestre")
    check(a, f"{W}x{H}: la scheda in uso è in vista", t and t["x"] >= r.left and t["x"] + min(t["w"], 60 * k) <= plus["x"] + 2)
# due documenti affiancati: strette, le colonne diventano righe
a.key("ctrl+shift+d"); time.sleep(.8); names = lambda: [e for e in a.items() if e["nome"] in ("b.pdf", "c.pdf") and e["tipo"] == "Button"]
for W, rows in ((1500, False), (640, True), (1500, False)):
    size(W, 800); n = names(); a.shot().save(a.dir / f"aree-{W}.png"); check(a, f"aree a {W}: {'righe' if rows else 'colonne'}", len(n) == 2 and (abs(n[0]["x"] - n[1]["x"]) < 5) == rows or TEXT > 100)
a.key("ctrl+shift+d"); time.sleep(.6)
# un pannello senza posto si apre sopra la pagina, si richiude, e con lo spazio torna accanto
size(766, 800); a.key("alt+1"); time.sleep(.4)
def has(n): return any(e["nome"] == n for e in a.items())
if TEXT == 100:
    check(a, "stretta: i pannelli sono richiami", not has("Comprimi il pannello")); a.press("Indice"); a.shot().save(a.dir / "cassetto.png"); check(a, "un clic apre il cassetto", has("Comprimi il pannello"))
    a.key("esc"); time.sleep(.5); check(a, "Esc lo chiude", not has("Comprimi il pannello"))
    r = a.rect(); strip = lambda: next(e for e in a.items() if e["nome"] == "Indice" and e["x"] < r.left + 130 * k); e = strip(); p = (e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)
    for i, want in enumerate((True, False, True)): a.over(*p); a.click(*p); time.sleep(.6); check(a, f"clic {i + 1} sulla stessa icona: {'aperto' if want else 'chiuso'}", has("Comprimi il pannello") == want)
    a.key("esc"); size(1500, 900); check(a, "allargando tornano accanto", sum(e["nome"] == "Comprimi il pannello" for e in a.items()) == 2)
    size(480, 640); a.press("Pannello destro"); a.shot().save(a.dir / "cassetto-stretto.png"); check(a, "strettissima: il richiamo è nella barra", has("Comprimi il pannello")); a.key("esc"); time.sleep(.3)
    a.press("Altri comandi"); a.shot().save(a.dir / "altri.png"); check(a, "i comandi che non stanno sono nel menu", any(e["tipo"] == "MenuItem" and e["nome"].startswith("Presenta") for e in a.items())); a.key("esc"); time.sleep(.3)
    a.press("Aree di lavoro"); a.shot().save(a.dir / "aree.png"); check(a, "le aree sono in un menu", any(e["tipo"] == "MenuItem" and "Commenta" in e["nome"] for e in a.items())); a.key("esc"); time.sleep(.3)
    a.key("ctrl+h"); time.sleep(.6); look("home-480", 480, 640, tall=False); a.key("ctrl+,"); time.sleep(.6); look("personalizza-480", 480, 640, tall=False)
a.kill(); sys.exit(not ok)
