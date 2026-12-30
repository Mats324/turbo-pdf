"""Preme ogni pulsante e ogni scorciatoia come farebbe una persona e dice quali non fanno nulla.
Uso: comandi.py <cartella con turboPDF.exe> <pdf di prova> <cartella di lavoro> [1-9 | tasti | titolo | testo ...]
Prima di ogni clic chiede a Windows che cosa c'è in quel punto: un pulsante nella zona di trascinamento della finestra è morto, anche se riceve i messaggi."""
import ctypes, json, pathlib, subprocess, sys, time
from ctypes import wintypes as w
HERE = pathlib.Path(__file__).parent
exec((HERE / "imprevisti.py").read_text(encoding="utf-8").split("def blocco")[0].replace("__file__", repr(str(HERE / "imprevisti.py"))))
from PIL import Image, ImageChops
u, g = ctypes.windll.user32, ctypes.windll.gdi32; ctypes.windll.shcore.SetProcessDpiAwareness(2)
for f in (u.PostMessageW, u.SendMessageW): f.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u.SendMessageW.restype = ctypes.c_ssize_t; u.ScreenToClient.argtypes = [w.HWND, ctypes.POINTER(w.POINT)]; u.PrintWindow.argtypes = [w.HWND, w.HDC, w.UINT]; u.GetWindowDC.restype = w.HDC; u.ReleaseDC.argtypes = [w.HWND, w.HDC]
g.CreateCompatibleDC.restype = w.HDC; g.CreateCompatibleDC.argtypes = [w.HDC]; g.CreateCompatibleBitmap.restype = w.HBITMAP; g.CreateCompatibleBitmap.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int]
g.SelectObject.argtypes = [w.HDC, w.HGDIOBJ]; g.DeleteObject.argtypes = [w.HGDIOBJ]; g.DeleteDC.argtypes = [w.HDC]; g.GetDIBits.argtypes = [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
lp = lambda x, y: (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)
VK = dict(ctrl=0x11, shift=0x10, alt=0x12, enter=13, esc=27, tab=9, delete=0x2E, home=0x24, end=0x23, down=0x28, up=0x26, left=0x25, right=0x27, pagedown=0x22, pageup=0x21, space=32, f1=0x70, f3=0x72, f6=0x75, f11=0x7A, **{"+": 0xBB, "-": 0xBD, ",": 0xBC})

class Win(App):
    def open(self, *a, wait=3.0):
        self.start(*a, wait=wait); self.h = self.windows()[0][0]; self.awake()
    def awake(self):
        # in fondo alla pila e senza prendere il fuoco: chi usa il PC non se la trova davanti
        if u.IsIconic(self.h): u.ShowWindow(self.h, 4); time.sleep(.6)
        u.SetWindowPos(w.HWND(self.h), w.HWND(1), 0, 0, 0, 0, 0x13)
    def windows(self):
        out = []
        @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def cb(h, _):
            p = w.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); b = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, b, 200); c = ctypes.create_unicode_buffer(60); u.GetClassNameW(h, c, 60)
            if p.value == self.p.pid and u.IsWindowVisible(h): out.append((h, b.value, c.value))
            return True
        u.EnumWindows(cb, 0); return sorted(out, key=lambda x: not x[1].endswith("turboPDF"))
    def shot(self):
        r = w.RECT(); u.GetWindowRect(self.h, ctypes.byref(r)); W, H = r.right - r.left, r.bottom - r.top
        d = u.GetWindowDC(self.h); m = g.CreateCompatibleDC(d); b = g.CreateCompatibleBitmap(d, W, H); g.SelectObject(m, b); u.PrintWindow(self.h, m, 2)
        bi = (ctypes.c_uint32 * 10)(40, W, (-H) & 0xFFFFFFFF, 1 | 32 << 16, 0, 0, 0, 0, 0, 0); buf = ctypes.create_string_buffer(W * H * 4); g.GetDIBits(m, b, 0, H, buf, bi, 0)
        g.DeleteObject(b); g.DeleteDC(m); u.ReleaseDC(self.h, d); return Image.frombuffer("RGB", (W, H), buf, "raw", "BGRX", 0, 1).copy()
    def items(self):
        # ogni tanto Windows non restituisce nulla: una finestra senza controlli non esiste, si richiede
        for _ in range(4):
            r = subprocess.run(["pwsh", "-NoProfile", "-File", str(HERE / "elementi.ps1"), str(self.p.pid)], capture_output=True, text=True, encoding="utf-8"); l = json.loads(r.stdout or "[]")
            if l: break
            time.sleep(.8)
        return l
    def client(self, x, y): q = w.POINT(int(x), int(y)); u.ScreenToClient(self.h, ctypes.byref(q)); return q.x, q.y
    def over(self, x, y):
        if u.IsIconic(self.h): self.awake()
        c = self.client(x, y)
        for k in (3, 0): u.PostMessageW(self.h, 0x200, 0, lp(c[0] - k, c[1])); time.sleep(.03)
        time.sleep(.12); return u.SendMessageW(self.h, 0x84, 0, lp(x, y))
    def click(self, x, y): c = self.client(x, y); u.PostMessageW(self.h, 0x201, 1, lp(*c)); time.sleep(.04); u.PostMessageW(self.h, 0x202, 0, lp(*c))
    def key(self, k):
        t = k.split("+") if k != "ctrl++" else ["ctrl", "+"]; tid = u.GetWindowThreadProcessId(self.h, None); me = ctypes.windll.kernel32.GetCurrentThreadId()
        u.AttachThreadInput(me, tid, True); st = (ctypes.c_ubyte * 256)(); u.GetKeyboardState(st); old = bytes(st)
        for m in t[:-1]: st[VK[m]] = 0x80
        u.SetKeyboardState(st); c = VK.get(t[-1]) or ord(t[-1].upper()); sc = u.MapVirtualKeyW(c, 0) << 16; alt = "alt" in t[:-1]
        # con Alt Windows manda messaggi diversi: provarli con quelli normali nasconderebbe un difetto
        u.PostMessageW(self.h, 0x104 if alt else 0x100, c, 1 | sc | (1 << 29 if alt else 0)); time.sleep(.1); u.PostMessageW(self.h, 0x105 if alt else 0x101, c, 0xC0000001 | sc); time.sleep(.05)
        u.SetKeyboardState((ctypes.c_ubyte * 256)(*old)); u.AttachThreadInput(me, tid, False)
    def modals(self):
        """Finestre di Windows aperte dal programma. Quella di stampa vive in un altro processo: si riconosce dal titolo."""
        out = [h for h, t, c in self.windows() if h != self.h and c == "#32770"]
        @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def cb(h, _):
            b = ctypes.create_unicode_buffer(80); c = ctypes.create_unicode_buffer(80); u.GetWindowTextW(h, b, 80); u.GetClassNameW(h, c, 80)
            if u.IsWindowVisible(h) and c.value == "ApplicationFrameWindow" and b.value.startswith("turboPDF - Stampa"): out.append(h)
            return True
        u.EnumWindows(cb, 0); return out
    def tidy(self):
        for _ in range(20):
            if u.IsWindowEnabled(self.h) and not self.modals(): break
            for h in self.modals(): u.PostMessageW(h, 0x111, 2, 0); u.PostMessageW(h, 0x10, 0, 0)
            time.sleep(.3)
        for h, t, c in self.windows():
            if h != self.h and t.endswith("turboPDF"): u.PostMessageW(h, 0x10, 0, 0); time.sleep(.5)
        for _ in range(2): self.key("esc"); time.sleep(.12)
    def effect(self, before, act, wait=.45):
        n = len(self.windows()); act()
        for _ in range(5):
            time.sleep(wait)
            if len(self.windows()) != n or not u.IsWindowEnabled(self.h): return 1.0
            d = ImageChops.difference(before, self.shot()).convert("L").point(lambda v: 255 if v > 24 else 0).histogram()[255]
            if d > 60: return d
        return 0

def press_all(a, where, skip=()):
    dead = 0; seen = set()
    for e in [e for e in a.items() if e["tipo"] in ("Button", "TabItem") and e["attivo"] and not e["acceso"] and where(e)]:
        x, y = e["x"] + e["w"] / 2, e["y"] + e["h"] / 2
        if e["nome"] in skip or (e["nome"], round(x)) in seen: continue
        seen.add((e["nome"], round(x))); hit = a.over(x, y); time.sleep(.25); v = a.effect(a.shot(), lambda: a.click(x, y)) if hit == 1 else -1
        if v == 0:
            # una sola ripetizione, dopo aver rimesso tutto in ordine: distingue un pulsante morto da una finestra ancora in chiusura
            a.shot().save(a.dir / f"morto-{len(seen)}.png"); a.tidy(); time.sleep(1)
            # un clic di prima può aver spostato o tolto il pulsante: si cerca dov'è adesso
            now = [i for i in a.items() if i["nome"] == e["nome"] and i["attivo"] and i["tipo"] == e["tipo"]]
            if not now: continue
            n = min(now, key=lambda i: abs(i["x"] - e["x"]) + abs(i["y"] - e["y"]))
            if n["acceso"]: continue
            x, y = n["x"] + n["w"] / 2, n["y"] + n["h"] / 2; a.over(x, y); time.sleep(.3); v = a.effect(a.shot(), lambda: a.click(x, y))
        if v <= 0: dead += 1; print(f"  {'WINDOWS LO PRENDE' if v < 0 else 'nessun effetto   '}  {e['nome']}")
        a.tidy()
        if a.p.poll() is not None: print("  IL PROGRAMMA SI È CHIUSO dopo", e["nome"]); return dead + 1
    check(a, f"{len(seen)} pulsanti, {dead} senza effetto", dead == 0 and seen); return dead

def area(n):
    a = Win(f"area{n}"); a.open(a.docs[0]); a.key(f"alt+{n}"); time.sleep(.8)
    r = w.RECT(); u.GetWindowRect(a.h, ctypes.byref(r)); side = r.left + 75 * u.GetDpiForWindow(a.h) / 96
    press_all(a, lambda e: e["y"] > r.top + 55 and e["x"] > side and e["w"] > 12, skip=("Chiudi il pannello", "Comprimi il pannello", "Apri il pannello", a.docs[0].name)); a.kill()
def titolo():
    a = Win("titolo"); a.open(*a.docs[:2]); r = w.RECT(); u.GetWindowRect(a.h, ctypes.byref(r))
    press_all(a, lambda e: e["y"] < r.top + 55 and e["w"] > 8, skip=("Riduci a icona", "Ingrandisci", "Chiudi", "Minimize", "Maximize", "Close", "Chiudi scheda")); a.kill()
def tasti():
    a = Win("tasti"); a.open(*a.docs[:2]); dead = []
    from itertools import chain
    for k in chain((f"alt+{i}" for i in range(9, 0, -1)), "ctrl+k ctrl+f ctrl+g ctrl+p ctrl+o ctrl+shift+s ctrl++ ctrl+- ctrl+0 ctrl+1 ctrl+2 ctrl+r ctrl+i ctrl+b ctrl+shift+b ctrl+d ctrl+j ctrl+, ctrl+h ctrl+shift+l ctrl+shift+h f1 f6 f11 ctrl+tab ctrl+shift+tab pagedown end home down right ctrl+a h e n p v ctrl+n".split()):
        back = k in ("f11", "ctrl+i", "ctrl+b", "ctrl+shift+b", "ctrl+j", "ctrl+shift+l", "ctrl+shift+h")
        if a.effect(a.shot(), lambda: a.key(k), .3) == 0: dead.append(k)
        time.sleep(.15); a.tidy() if k not in "henp" else None
        if back: a.key(k); time.sleep(.4)
        if k in ("ctrl+,", "ctrl+h"): a.key("alt+1"); time.sleep(.4)
    print("  senza effetto visibile:", dead or "nessuna"); check(a, "scorciatoie", not dead); a.kill()

def testo():
    """Riscrive un paragrafo sulla pagina, gli cambia aspetto, lo sposta, aggiunge testo e una nota, poi salva e rilegge."""
    a = Win("testo"); a.open(a.docs[0]); d = a.docs[0]; r = w.RECT(); u.GetWindowRect(a.h, ctypes.byref(r)); P = lambda x, y: (r.left + x, r.top + y)
    cli = EXE / "turbopdf-cli.exe"; read = lambda: subprocess.run([cli, "testo", d, "--pagine", "1"], capture_output=True, text=True, encoding="utf-8").stdout
    say = lambda s: [u.PostMessageW(a.h, 0x102, ord(c), 1) or time.sleep(.02) for c in s]
    pick = lambda n: next(((e["x"] + e["w"] / 2, e["y"] + e["h"] / 2) for e in a.items() if e["nome"].startswith(n) and e["y"] > r.top + 100 and e["x"] < r.left + 1330), None)
    a.key("alt+3"); time.sleep(1.5); a.over(*P(740, 333)); a.click(*P(740, 333)); time.sleep(.8); a.key("ctrl+a"); say("Titolo cambiato sulla pagina"); time.sleep(.3)
    for n in ("Corsivo", "Al centro"): a.click(*pick(n)); time.sleep(.3)
    a.shot().save(a.dir / "scrivo.png"); a.key("esc"); time.sleep(1.5); a.shot().save(a.dir / "scritto.png")
    a.click(*P(740, 333)); time.sleep(.8); g = pick("Sposta il testo")
    where = lambda: next((l.split("(")[1].split(")")[0] for l in subprocess.run([cli, "paragrafi", d, "--pagina", "1"], capture_output=True, text=True, encoding="utf-8").stdout.splitlines() if "Titolo cambiato" in l), None)
    a.key("ctrl+s"); time.sleep(1.8); check(a, "paragrafo riscritto e salvato", "Titolo cambiato sulla pagina" in " ".join(read().split())); start = where(); a.click(*P(740, 333)); time.sleep(1); g = pick("Sposta il testo")
    if g:
        a.over(*g); c = a.client(*g); u.PostMessageW(a.h, 0x201, 1, lp(*c))
        for i in range(1, 9): u.PostMessageW(a.h, 0x200, 1, lp(c[0] + i * 6, c[1] + i * 8)); time.sleep(.03)
        u.PostMessageW(a.h, 0x202, 0, lp(c[0] + 48, c[1] + 64)); time.sleep(.4)
    a.shot().save(a.dir / "sposto.png"); a.key("ctrl+s"); time.sleep(1.8); end = where(); print("     ", start, "->", end); check(a, "trascinato con la presa", start and end and float(end.split(",")[0]) - float(start.split(",")[0]) > 20)
    x = pick("Aggiungi testo"); x = x or next((e["x"] + e["w"] / 2, e["y"] + e["h"] / 2) for e in a.items() if e["nome"].startswith("Aggiungi testo")); a.over(*x); a.click(*x); time.sleep(.5); a.click(*P(450, 475)); time.sleep(.8); say("Riga nuova"); a.shot().save(a.dir / "nuovo.png"); a.key("ctrl+enter"); time.sleep(1.2)
    a.key("alt+2"); time.sleep(.6); a.click(*P(700, 200)); a.key("n"); time.sleep(.3); a.click(*P(1000, 420)); time.sleep(.8); say("Nota scritta qui"); a.shot().save(a.dir / "nota.png"); a.key("ctrl+enter"); time.sleep(1); a.key("ctrl+s"); time.sleep(1.8)
    a.shot().save(a.dir / "fine.png"); check(a, "testo nuovo", "Riga nuova" in read()); check(a, "nota", "Nota scritta qui" in subprocess.run([cli, "commenti", d], capture_output=True, text=True, encoding="utf-8").stdout); a.kill()

for k in sys.argv[4:] or [*map(str, range(1, 10)), "titolo", "tasti", "testo"]: area(int(k)) if k.isdigit() else globals()[k]()
sys.exit(not ok)
