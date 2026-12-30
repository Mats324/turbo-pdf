"""Rifà le immagini del README sul programma vero, con preferenze sue e solo PDF pubblici. Meno di un minuto.
Uso: immagini.py <cartella con turboPDF.exe> <guida.pdf> <standard.pdf> <cartella di lavoro> [cartella delle immagini]
Guida: IRS Publication 17; standard: NIST FIPS 197. Sono del governo degli Stati Uniti, di pubblico dominio."""
import atexit, pathlib, shutil, subprocess, sys, time
HERE = pathlib.Path(__file__).parent
STANDARD, OUT = sys.argv.pop(3), pathlib.Path(sys.argv.pop(4) if len(sys.argv) > 4 else HERE.parent / "docs/immagini")
exec((HERE / "comandi.py").read_text(encoding="utf-8").split("def press_all")[0].replace("__file__", repr(str(HERE / "comandi.py"))))

a = Win("immagini")
@atexit.register
def stop():
    if a.p and a.p.poll() is None: subprocess.run(["taskkill", "/F", "/T", "/PID", str(a.p.pid)], capture_output=True)
for f in a.docs: f.unlink()
a.docs = [a.dir / "Standard.pdf", a.dir / "Guida fiscale.pdf"]
shutil.copy(STANDARD, a.docs[0]); shutil.copy(PDF, a.docs[1])

SIZE = 1880, 1080
# punti della prima pagina, a questa grandezza: il titolo, e da dove a dove evidenziarlo
TITLE, FROM, TO = (720, 270), (668, 284), (966, 334)
def size(): u.SetWindowPos(w.HWND(a.h), None, 0, 0, *SIZE, 0x16); time.sleep(1.2)
def at(x, y): q = w.POINT(int(x), int(y)); u.ClientToScreen(w.HWND(a.h), ctypes.byref(q)); return q.x, q.y
def view():
    """La finestra senza il bordo invisibile di Windows, che nelle fotografie è nero."""
    r, c = w.RECT(), w.RECT(); u.GetWindowRect(a.h, ctypes.byref(r)); u.GetClientRect(w.HWND(a.h), ctypes.byref(c)); x, y = at(0, 0)
    return a.shot().crop((x - r.left, y - r.top, x - r.left + c.right, y - r.top + c.bottom))
def save(name): time.sleep(.5); view().save(OUT / f"{name}.png", optimize=True); print(name, (OUT / f"{name}.png").stat().st_size)
def button(name):
    e = next(e for e in a.items() if e["nome"].startswith(name) and e["w"]); p = e["x"] + e["w"] / 2, e["y"] + e["h"] / 2; a.over(*p); a.click(*p); time.sleep(.5); return p
def drag(x, y, x2, y2):
    post = lambda m, k, x, y: (u.PostMessageW(a.h, m, k, lp(x, y)), time.sleep(.02))
    post(0x200, 0, x, y); post(0x201, 1, x, y)
    for i in range(1, 13): post(0x200, 1, x + (x2 - x) * i / 12, y + (y2 - y) * i / 12)
    post(0x202, 0, x2, y2); time.sleep(.6)

OUT.mkdir(parents=True, exist_ok=True); a.open(*a.docs, wait=3.5); size()

# per prima: dopo un blocco l'avviso la coprirebbe
a.key("ctrl+,"); time.sleep(.8); save("personalizza")
# un paragrafo aperto per essere riscritto
a.key("alt+3"); time.sleep(.8); a.over(*at(*TITLE)); a.click(*at(*TITLE)); time.sleep(1); save("scrivi"); a.key("esc"); time.sleep(.6)
# un titolo evidenziato, con il nome del comando sotto il puntatore
a.key("alt+2"); time.sleep(.6); p = button("Evidenzia"); drag(*FROM, *TO); a.over(*p); time.sleep(.6); save("commenta")
time.sleep(2.5); a.kill(); a.open(wait=2.2); size(); save("ripreso")
a.kill()
