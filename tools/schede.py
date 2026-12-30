"""Prova schede e finestre sul programma vero: ordine, blocco, chiusure, riaperture, coppia affiancata, trascinamento fuori e fra finestre, gruppi, chiusura totale.
Uso: schede.py <cartella con turboPDF.exe> <pdf di prova | -> <cartella di lavoro> [prova...]   Con «-» i PDF si generano. Le prove sono indipendenti: si possono lanciare insieme, con cartelle diverse."""
import atexit, ctypes, json, pathlib, subprocess, sys, time
from ctypes import wintypes as w
HERE = pathlib.Path(__file__).parent
def make(path, title, pages=12):
    """Un PDF piccolo con testo vero, senza librerie."""
    objs = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Count %d/Kids[%s]>>" % (pages, b" ".join(b"%d 0 R" % (4 + 2 * i) for i in range(pages))), b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    for i in range(pages):
        s = f"BT /F1 28 Tf 72 760 Td ({title} pagina {i + 1}) Tj 0 -40 Td /F1 12 Tf (Testo di prova per le schede.) Tj ET".encode()
        objs += [b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Resources<</Font<</F1 3 0 R>>>>/Contents %d 0 R>>" % (5 + 2 * i), b"<</Length %d>>stream\n%s\nendstream" % (len(s), s)]
    out, at = bytearray(b"%PDF-1.4\n"), []
    for n, o in enumerate(objs, 1): at.append(len(out)); out += b"%d 0 obj" % n + o + b"endobj\n"
    x = len(out); out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % a for a in at) + b"trailer<</Size %d/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF" % (len(objs) + 1, x)
    pathlib.Path(path).write_bytes(out)
if sys.argv[2] == "-":
    base = pathlib.Path(sys.argv[3]); base.mkdir(parents=True, exist_ok=True); sys.argv[2] = str(base / "prova.pdf"); make(sys.argv[2], "Prova")
exec((HERE / "comandi.py").read_text(encoding="utf-8").split("def press_all")[0].replace("__file__", repr(str(HERE / "comandi.py"))))
VK.update(f4=0x73)

STARTED = []
@atexit.register
def tidy_up():
    """Una prova interrotta non lascia programmi aperti. Ferma solo quelli avviati qui, per numero."""
    for a in STARTED:
        if a.p and a.p.poll() is None: subprocess.run(["taskkill", "/F", "/T", "/PID", str(a.p.pid)], capture_output=True)

class Tabs(Win):
    def __init__(self, name):
        super().__init__(name); STARTED.append(self)
        for f in self.docs: make(f, f.stem.upper())
    def win(self): return [h for h, t, _ in self.windows() if t.endswith("turboPDF")]
    def state(self):
        """Sessione scritta sul disco: si aggiorna ogni due secondi."""
        time.sleep(2.7); return self.session()
    def order(self): return [[pathlib.Path(t["path"]).stem for t in x["tabs"]] for x in self.state()["windows"]]
    def tab(self, name, h=None):
        """Centro della scheda, nella finestra data, in coordinate dello schermo."""
        r = w.RECT(); u.GetWindowRect(h or self.h, ctypes.byref(r))
        e = next(e for e in self.items() if e["tipo"] == "TabItem" and e["nome"].split(",")[0].startswith(name) and r.left <= e["x"] < r.right and r.top <= e["y"] < r.bottom)
        return e["x"] + min(40, e["w"] / 2), e["y"] + e["h"] / 2
    def drag(self, a, b, hold=None):
        """Trascina fra due punti dello schermo. I messaggi vanno alla finestra di partenza, come fa Windows durante una presa."""
        p, q = self.client(*a), self.client(*b); u.PostMessageW(self.h, 0x200, 0, lp(*p)); time.sleep(.1); u.PostMessageW(self.h, 0x201, 1, lp(*p)); time.sleep(.05)
        for i in range(1, 15): u.PostMessageW(self.h, 0x200, 1, lp(p[0] + (q[0] - p[0]) * i / 14, p[1] + (q[1] - p[1]) * i / 14)); time.sleep(.03)
        time.sleep(.25)
        # senza foto non c'è ridisegno: è il caso difficile, e va provato
        if hold: self.shot().save(self.dir / hold)
        u.PostMessageW(self.h, 0x202, 0, lp(*q)); time.sleep(.9)
    def palette(self, s):
        self.key("ctrl+k"); time.sleep(.5)
        for c in s: u.PostMessageW(self.h, 0x102, ord(c), 1); time.sleep(.012)
        time.sleep(.45); self.key("enter"); time.sleep(.7)
    def rect(self, h=None): r = w.RECT(); u.GetWindowRect(h or self.h, ctypes.byref(r)); return r
    def place(self, h, x, y, W, H, top=False): u.SetWindowPos(w.HWND(h), w.HWND(-1 if top else 0), x, y, W, H, 0x10); time.sleep(.5)
    def by(self, name):
        """Centro di un controllo, nella finestra in uso: con più finestre lo stesso pulsante c'è più volte."""
        r = self.rect(); return next((e["x"] + e["w"] / 2, e["y"] + e["h"] / 2) for e in self.items() if e["nome"].startswith(name) and r.left <= e["x"] + e["w"] / 2 < r.right and r.top <= e["y"] < r.bottom)
    def press(self, name): p = self.by(name); hit = self.over(*p); self.click(*p); time.sleep(.6); return hit == 1
    def mark(self):
        self.key("ctrl+a"); time.sleep(.4); self.palette("Evidenzia"); time.sleep(.8)

def ordine():
    a = Tabs("ordine"); a.open(*a.docs); check(a, "in ordine di apertura", a.order() == [["a", "b", "c"]])
    a.drag(a.tab("c"), (a.tab("a")[0] - 30, a.tab("a")[1]), "trascino.png"); check(a, "trascinata all'inizio", a.order() == [["c", "a", "b"]])
    a.palette("Sposta la scheda a destra"); check(a, "spostata con il comando", a.order() == [["a", "c", "b"]])
    a.palette("Blocca o sblocca"); s = a.state()["windows"][0]; a.shot().save(a.dir / "bloccata.png")
    check(a, "bloccata va all'inizio e resta attiva", [pathlib.Path(t["path"]).stem for t in s["tabs"]] == ["c", "a", "b"] and s["tabs"][0]["pinned"] and s["active"] == 0)
    a.drag(a.tab("b"), (a.tab("c")[0] - 30, a.tab("c")[1])); check(a, "nessuna passa davanti a una bloccata", a.order() == [["c", "b", "a"]])
    a.kill(); a.start(wait=3.5); a.h = a.win()[0]; s = a.state()["windows"][0]; check(a, "ordine e blocco tornano al riavvio", [pathlib.Path(t["path"]).stem for t in s["tabs"]] == ["c", "b", "a"] and s["tabs"][0]["pinned"]); a.kill()

def chiudi():
    a = Tabs("chiudi"); a.open(*a.docs); a.key("ctrl+tab"); time.sleep(.4); a.key("ctrl+w"); time.sleep(.6); check(a, "chiusa la prima", a.order() == [["b", "c"]])
    a.key("ctrl+shift+t"); time.sleep(1.2); s = a.state(); check(a, "riaperta al suo posto e davanti", a.order() == [["a", "b", "c"]] and s["windows"][0]["active"] == 0 and not s["closed"])
    a.mark(); a.palette("Chiudi tutte le schede"); time.sleep(.6); check(a, "chiudendo tutte, quella modificata chiede", a.order() == [["a"]]); a.shot().save(a.dir / "domanda.png")
    a.key("esc"); time.sleep(.5); s = a.state(); check(a, "rinunciando resta aperta", len(s["windows"][0]["tabs"]) == 1 and len(s["closed"]) == 2)
    a.kill(); a.start(wait=3.5); a.h = a.win()[0]; a.key("ctrl+shift+t"); time.sleep(1.2); check(a, "le chiuse si riaprono anche dopo un riavvio", len(a.order()[0]) == 2); a.kill()

def molte():
    a = Tabs("molte"); a.open(*a.docs); a.mark(); a.key("ctrl+tab"); time.sleep(.5); a.mark(); before = [d.read_bytes() for d in a.docs]
    a.palette("Chiudi tutte le schede"); time.sleep(.6); a.shot().save(a.dir / "domanda.png"); check(a, "una domanda sola per due schede modificate", len(a.order()[0]) == 2)
    a.premi("Lasciale aperte"); a.premi("Continua"); time.sleep(.5); check(a, "«Lasciale aperte»", len(a.order()[0]) == 2 and [d.read_bytes() for d in a.docs] == before)
    a.palette("Chiudi tutte le schede"); time.sleep(.6); a.premi("Continua"); time.sleep(2); check(a, "«Salva e chiudi» salva le due modificate e solo quelle", a.order() == [[]] and [a.noted(i) for i in range(3)] == [True, False, True]); a.kill()

def coppia():
    a = Tabs("coppia"); a.open(*a.docs[:2]); a.key("ctrl+shift+d"); time.sleep(1); a.shot().save(a.dir / "coppia.png"); s = a.state()["windows"][0]; check(a, "due schede affiancate", s["board"] and sorted(s["board"]["tabs"]) == [0, 1])
    front = s["active"]; r = a.rect(); names = [e for e in a.items() if e["nome"] in ("a.pdf", "b.pdf") and e["tipo"] != "TabItem" and r.top + 60 < e["y"] < r.top + 260 and e["x"] < r.right - 380]
    other = next(e for e in names if e["nome"][0] != "ab"[front]); x, y = other["x"] + 60, other["y"] + 300; a.over(x, y); a.click(x, y); time.sleep(.6); check(a, "un clic sulla pagina accanto la rende attiva", a.state()["windows"][0]["active"] != front)
    check(a, "«Scorrono insieme» risponde al clic", a.press("Scorrono insieme")); before = [t["scroll"][1] for t in a.state()["windows"][0]["tabs"]]
    u.PostMessageW(a.h, 0x200, 0, lp(*a.client(x, y)))
    for _ in range(10): u.PostMessageW(a.h, 0x20A, (-120 & 0xFFFF) << 16, lp(x, y)); time.sleep(.03)
    s = a.state()["windows"][0]; d = [t["scroll"][1] - b for t, b in zip(s["tabs"], before)]; print("      spostamento", d); check(a, "scorrono della stessa distanza", d[0] > 100 and abs(d[0] - d[1]) < 1)
    z = [t["zoom"] for t in s["tabs"]]; a.press("Si ingrandiscono insieme"); a.over(x, y); a.click(x, y); a.key("ctrl++"); time.sleep(.4); a.key("ctrl++"); time.sleep(.4); n = [t["zoom"] for t in a.state()["windows"][0]["tabs"]]; k = [b / c for b, c in zip(n, z)]; print("      ingrandimento", k); check(a, "si ingrandiscono insieme", k[0] > 1.2 and abs(k[0] - k[1]) < .01)
    a.palette("Aree una sopra"); a.shot().save(a.dir / "sopra.png"); check(a, "una sopra l'altra", a.state()["windows"][0]["board"]["form"] == "rows")
    a.kill(); a.start(wait=3.5); a.h = a.win()[0]; p = a.state()["windows"][0]["board"]; a.shot().save(a.dir / "ripresa.png"); check(a, "le aree tornano al riavvio", p and p["form"] == "rows" and p["scroll"] and p["zoom"])
    a.key("ctrl+w"); time.sleep(.8); s = a.state()["windows"][0]; check(a, "chiudendone una resta l'altra", len(s["tabs"]) == 1 and s["board"] is None); a.kill()

def aree():
    a = Tabs("aree"); a.open(*a.docs); a.palette("Dividi in quattro"); time.sleep(1.5); s = a.state()["windows"][0]; a.shot().save(a.dir / "quattro.png")
    check(a, "quattro aree con tre documenti: la quarta è un'altra vista", len(s["board"]["tabs"]) == 4 and len(s["tabs"]) == 4 and len({t["path"] for t in s["tabs"]}) == 3)
    a.palette("Dividi in tre"); time.sleep(.8); s = a.state()["windows"][0]; a.shot().save(a.dir / "tre.png"); check(a, "tre aree, nessuna scheda chiusa", len(s["board"]["tabs"]) == 3 and len(s["tabs"]) == 4)
    a.palette("Due aree affiancate"); check(a, "e di nuovo una", a.state()["windows"][0]["board"] is None); a.kill()

def gemelle():
    a = Tabs("gemelle"); a.open(a.docs[0]); before = a.docs[0].read_bytes(); a.palette("Duplica la scheda"); time.sleep(1.2); check(a, "due viste dello stesso documento", a.order() == [["a", "a"]])
    a.key("pagedown"); time.sleep(.3); a.mark(); s = a.state()["windows"][0]; a.shot().save(a.dir / "gemelle.png"); check(a, "ognuna col suo punto di lettura", s["tabs"][0]["scroll"] != s["tabs"][1]["scroll"]); n = [e["nome"] for e in a.items() if e["tipo"] == "TabItem"]; print("     ", n); check(a, "la modifica si vede in tutte e due", sum("da salvare" in x for x in n) == 2); check(a, "una sola copia di recupero", len(a.drafts()) == 1)
    a.key("ctrl+w"); time.sleep(.8); a.shot().save(a.dir / "chiusa.png"); check(a, "chiuderne una non chiede e non perde nulla", a.order() == [["a"]] and a.docs[0].read_bytes() == before); a.key("ctrl+s"); time.sleep(1.5); check(a, "l'altra salva la modifica", a.noted(0)); time.sleep(1.2); check(a, "e la copia sparisce", not a.drafts())
    a.palette("Duplica la scheda"); time.sleep(1.2); a.key("ctrl+tab"); time.sleep(.4); a.key("end"); time.sleep(.3); a.mark(); a.key("ctrl+s"); time.sleep(1.5); a.key("ctrl+tab"); time.sleep(.5); a.shot().save(a.dir / "dopo.png"); a.key("ctrl+w"); time.sleep(.8); check(a, "dopo il salvataggio dell'una, l'altra si chiude senza domande", len(a.order()[0]) == 1)
    a.kill()

def pigre():
    a = Tabs("pigre"); d = []
    for i in range(30): f = a.dir / f"doc{i:02}.pdf"; make(f, f"Documento {i}", 40); d.append(str(f))
    (a.cfg / "session.json").write_text(json.dumps({"starts": 0, "windows": [{"bounds": [60, 60, 1200, 800], "active": 3, "panel": 0, "mode": 0, "tabs": [{"path": p, "fit": 1, "scroll": [0, 900 if i == 7 else 0]} for i, p in enumerate(d)]}]}), encoding="utf-8")
    pathlib.Path(d[9]).unlink(); a.open(wait=3.5); a.shot().save(a.dir / "trenta.png"); s = a.state()["windows"][0]; check(a, "trenta schede tornano, attiva la quarta", len(s["tabs"]) == 30 and s["active"] == 3)
    threads = lambda: next(int(l.split()[0]) for l in subprocess.run(["pwsh", "-NoProfile", "-c", f"(Get-Process -Id {a.p.pid}).Threads.Count"], capture_output=True, text=True).stdout.splitlines() if l.strip()); n = threads()
    for _ in range(4): a.key("ctrl+tab"); time.sleep(.5)
    s = a.state()["windows"][0]; a.shot().save(a.dir / "sveglia.png"); m = threads(); print("      thread", n, "poi", m); check(a, "si caricano solo quelle guardate", s["active"] == 7 and 1 <= m - n <= 12); check(a, "al punto in cui erano", abs(s["tabs"][7]["scroll"][1] - 900) < 2)
    a.key("ctrl+tab"); time.sleep(.3); a.key("ctrl+tab"); time.sleep(1); a.shot().save(a.dir / "mancante.png"); check(a, "un file sparito resta una scheda che lo dice", a.p.poll() is None and any("non si apre" in e["nome"] for e in a.items())); a.kill()

def fuori():
    a = Tabs("fuori"); a.open(*a.docs); r = a.rect(); a.place(a.h, 60, 60, 900, 700, True); first = a.h
    a.drag(a.tab("b"), (1250, 300)); time.sleep(2); l = a.win(); check(a, "trascinata fuori fa una finestra", len(l) == 2 and sorted(map(len, a.order())) == [1, 2])
    if len(l) < 2: return a.kill()
    second = next(h for h in l if h != first); r = a.rect(second); print("      nuova finestra a", r.left, r.top); check(a, "nasce dove la si è lasciata", abs(r.left - 1130) < 60 and abs(r.top - 278) < 60)
    a.place(second, 1000, 60, 850, 700, True); a.h = first; a.drag(a.tab("a", first), a.tab("b", second)); time.sleep(1); a.shot().save(a.dir / "passata.png")
    check(a, "passa a un'altra finestra", sorted(a.order()) == [["a", "b"], ["c"]] or sorted(a.order()) == [["b", "a"], ["c"]])
    a.drag(a.tab("c", first), a.tab("b", second)); time.sleep(1.2); check(a, "con l'ultima scheda la finestra vuota si chiude", len(a.win()) == 1 and len(a.order()[0]) == 3); a.kill()

def pagina():
    a = Tabs("pagina"); a.open(*a.docs); r = a.rect(); a.drag(a.tab("a"), (r.left + 420, r.top + 560), "guida.png"); s = a.state()["windows"][0]; a.shot().save(a.dir / "posata.png")
    p = s["board"]; check(a, "lasciata sulla parte sinistra della pagina, si affianca lì", p and p["tabs"] == [0, 2] and s["active"] == 0); a.kill()

def finestre():
    a = Tabs("finestre"); a.open(*a.docs); first = a.h; a.palette("Sposta la scheda in una nuova"); time.sleep(2); a.h = next(h for h in a.win() if h != first); q, r = a.rect(first), a.rect()
    check(a, "la nuova non copre esattamente la vecchia", (q.left, q.top) != (r.left, r.top)); a.palette("Disponi le finestre"); time.sleep(1); q, r = a.rect(first), a.rect(); print("     ", [(k.left, k.top, k.right, k.bottom) for k in (q, r)])
    check(a, "disposte senza coprirsi", min(q.right, r.right) - max(q.left, r.left) < 30 or min(q.bottom, r.bottom) - max(q.top, r.top) < 30)
    a.press("Schede e finestre"); time.sleep(.4); a.press("Finestre aperte (2)"); time.sleep(.4); a.shot().save(a.dir / "elenco.png"); check(a, "elenco delle finestre aperte", sum(e["nome"].split(" ")[0] in ("a.pdf", "b.pdf", "c.pdf") and e["tipo"] == "MenuItem" for e in a.items()) >= 2); a.key("esc"); a.key("esc"); time.sleep(.3)
    a.palette("Finestre a cascata"); time.sleep(.8); q, r = a.rect(first), a.rect(); check(a, "a cascata, sfalsate", 20 < abs(q.top - r.top) < 80 and abs((q.right - q.left) - (r.right - r.left)) < 4)
    top = lambda: bool(u.GetWindowLongW(a.h, -20) & 8); a.palette("Finestra sempre davanti"); on = top(); a.palette("Finestra sempre davanti"); check(a, "sempre davanti si accende e si spegne", on and not top())
    a.palette("Riunisci tutte"); time.sleep(1.5); check(a, "riunite in una", len(a.win()) == 1 and sorted(a.order()[0]) == ["a", "b", "c"])
    a.palette("Sposta la scheda in una nuova"); time.sleep(2.5); n = sorted(a.order()); h = next(h for h in a.win() if h != a.h); u.PostMessageW(h, 0x10, 0, 0); time.sleep(1); c = a.state()["closed"]
    check(a, "una finestra chiusa sta fra le chiuse di recente", len(a.win()) == 1 and c and c[-1]["whole"]); a.key("ctrl+shift+t"); time.sleep(3); check(a, "e si riapre com'era", sorted(a.order()) == n)
    a.key("ctrl+q"); check(a, "Ctrl+Q chiude tutto", a.ended()); a.start(wait=4); check(a, "e al riavvio tornano tutte", sorted(a.order()) == n); a.kill()

def esci():
    a = Tabs("esci"); a.open(*a.docs[:2]); a.mark(); a.palette("Sposta la scheda in una nuova"); time.sleep(2); before = a.docs[1].read_bytes(); a.h = a.win()[0]
    a.key("ctrl+q"); time.sleep(1); check(a, "con modifiche chiede", a.p.poll() is None and len(a.win()) == 2); a.premi("Chiudi e riprendi"); a.premi("Continua"); check(a, "«riprendi» esce senza toccare il file", a.ended() and a.docs[1].read_bytes() == before and len(a.drafts()) == 1)
    a.start(wait=4); s = a.state(); check(a, "tornano finestre e modifiche", len(s["windows"]) == 2 and sum(bool(t["draft"]) for x in s["windows"] for t in x["tabs"]) == 1); a.h = a.win()[0]
    a.key("ctrl+q"); time.sleep(1); a.premi("Continua"); check(a, "«Salva tutto» salva ed esce", a.ended() and a.noted(1) and not a.drafts()); a.kill() if a.p.poll() is None else None

def pannelli():
    a = Tabs("pannelli"); a.open(a.docs[0]); a.place(a.h, 40, 40, 1400, 900); lay = lambda: a.state()["windows"][0]["layout"]; r = a.rect()
    side = lambda name: next(e for e in a.items() if e["nome"] == name and e["tipo"] == "Button" and e["y"] > r.top + 50 and e["x"] > r.left + 70); mid = lambda e: (e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)
    a.drag(mid(side("Indice")), (r.left + 760, r.top + 500), "guide.png"); d = lay()["dock"]; a.shot().save(a.dir / "staccato.png"); check(a, "trascinato sulla pagina si stacca", len(d["floats"]) == 1 and d["floats"][0]["group"]["panels"] == ["outline"])
    x, y, W, H = d["floats"][0]["at"]; k = u.GetDpiForWindow(a.h) / 96; head = next(e for e in a.items() if e["nome"] == "Indice" and e["tipo"] != "Button" and e["w"] > 150); p = (head["x"] + 60 * k, head["y"] + 16 * k); a.drag(p, (p[0] + 120 * k, p[1] - 60 * k)); f = lay()["dock"]["floats"][0]["at"]; print("     ", [x, y, W, H], f); check(a, "si sposta trascinandolo", abs(f[0] - x - 120) < 14 and abs(f[1] - y + 60) < 14)
    a.drag(mid(side("Cerca")), (r.left + 760, r.bottom - 40), "guide2.png"); l = lay(); a.shot().save(a.dir / "basso.png"); check(a, "trascinato in basso si ancora lì", l["dock"]["bottom"]["panels"] == ["search"] and l["bottom"])
    a.drag(mid(side("Miniature")), (r.right - 40, r.top + 500)); l = lay(); a.shot().save(a.dir / "destra.png"); check(a, "a destra entra nel gruppo", "pages" in l["dock"]["right"]["panels"] and l["dock"]["left"]["panels"] == ["extras"])
    a.kill(); a.start(wait=3.5); a.h = a.win()[0]; check(a, "i pannelli tornano al riavvio", lay()["dock"] == l["dock"]); a.palette("Ripristina la disposizione"); l = lay(); check(a, "e si rimettono com'erano", l["dock"]["left"]["panels"] == ["pages", "outline", "search", "extras"] and not l["dock"]["floats"])
    side0 = next(e for e in a.items() if e["nome"] == "Sposta o nascondi il pannello"); a.click(*mid(side0)); time.sleep(.6); a.press("Nascondi da solo"); a.shot().save(a.dir / "icone.png"); check(a, "si nasconde e restano le icone", lay()["dock"]["left"]["hide"]); before = a.shot(); v = a.effect(before, lambda: a.press("Indice")); a.shot().save(a.dir / "richiamato.png"); check(a, "un'icona lo richiama sopra la pagina", v > 2000)
    a.key("ctrl+f"); time.sleep(.5); a.shot().save(a.dir / "cerca.png"); check(a, "Ctrl+F apre la ricerca dovunque sia", any(e["tipo"] == "Edit" for e in a.items())); a.kill()

def ambienti():
    a = Tabs("ambienti"); a.open(*a.docs); say = lambda t: [u.PostMessageW(a.h, 0x102, ord(c), 1) or time.sleep(.02) for c in t]; sets = lambda: json.loads((a.cfg / "settings.json").read_text(encoding="utf-8"))["spaces"]
    a.palette("Dividi in due"); time.sleep(.6); a.palette("Salva l'ambiente"); say("Pratica"); time.sleep(.3); a.key("enter"); time.sleep(1.5); s = sets(); check(a, "ambiente salvato con schede e aree", [(x["name"], len(x["wins"][0]["tabs"]), len(x["wins"][0]["board"]["tabs"])) for x in s] == [("Pratica", 3, 2)] and a.state()["space"] == "Pratica")
    a.palette("Chiudi tutte le schede"); time.sleep(.8); a.key("ctrl+shift+e"); time.sleep(.8); a.shot().save(a.dir / "elenco.png"); check(a, "elenco con i modelli", any(e["nome"] == "Aggiungi" for e in a.items())); a.press("Aggiungi"); check(a, "un modello si aggiunge", [x["name"] for x in sets()] == ["Pratica", "Lettura"])
    a.press("Pratica: altre azioni"); a.press("Duplica"); check(a, "si duplica", "Pratica (copia)" in [x["name"] for x in sets()]); a.shot().save(a.dir / "elenco2.png")
    a.press("Pratica (copia): altre azioni"); a.press("Rinomina"); time.sleep(.5); a.key("ctrl+a"); say("Causa"); a.key("enter"); time.sleep(.8); check(a, "si rinomina", [x["name"] for x in sets()] == ["Pratica", "Causa", "Lettura"])
    a.press("Causa: altre azioni"); a.press("Elimina"); time.sleep(.5); a.key("enter"); time.sleep(.8); check(a, "si elimina", [x["name"] for x in sets()] == ["Pratica", "Lettura"])
    e = min((e for e in a.items() if e["nome"] == "Apri" and e["y"] > a.rect().top + 60), key=lambda e: e["y"]); a.over(e["x"] + 20, e["y"] + 10); a.click(e["x"] + 20, e["y"] + 10); time.sleep(3); s = a.state()["windows"]; a.h = a.win()[0]; a.shot().save(a.dir / "ripreso.png"); check(a, "riaperto com'era", len(s) == 1 and len(s[0]["tabs"]) == 3 and s[0]["board"] and len(s[0]["board"]["tabs"]) == 2)
    a.key("ctrl+shift+e"); time.sleep(.8); a.press("Applica"); time.sleep(1); s = a.state()["windows"][0]; a.shot().save(a.dir / "lettura.png"); check(a, "una disposizione si applica a ciò che è aperto", len(s["tabs"]) == 3 and s["board"] is None and s["layout"]["dock"]["right"]["hide"]); a.kill()

def passa():
    """Da un ambiente a un altro con lavoro da salvare: si chiede una volta, poi le finestre cambiano."""
    a = Tabs("passa"); one = lambda n, d: {"name": n, "wins": [{"bounds": [80 + 40 * i, 80, 1100, 760], "active": 0, "mode": 0, "tabs": [{"path": str(p), "fit": 1}]} for i, p in enumerate(d)]}
    (a.cfg / "settings.json").write_text(json.dumps({"welcomed": True, "theme": "light", "spaces": [one("Uno", a.docs[:1]), one("Due", a.docs[1:])]}), encoding="utf-8"); a.open(a.docs[0]); a.mark()
    a.key("ctrl+shift+e"); time.sleep(.8); e = [e for e in a.items() if e["nome"] == "Apri"]; p = max(e, key=lambda e: e["y"]); p = (p["x"] + p["w"] / 2, p["y"] + p["h"] / 2); a.over(*p); a.click(*p); time.sleep(1.2); a.shot().save(a.dir / "domanda.png"); check(a, "chiede prima di lasciare le modifiche", len(a.win()) == 1)
    a.premi("Continua"); time.sleep(4); s = a.state(); check(a, "salva, e apre le due finestre dell'altro", a.noted(0) and sorted(pathlib.Path(t["path"]).stem for x in s["windows"] for t in x["tabs"]) == ["b", "c"] and len(a.win()) == 2 and s["space"] == "Due"); a.kill()

def sopra():
    """«Salva con nome» sul file di un'altra scheda aperta: si rifiuta, e il file resta com'è. Con un nome libero salva."""
    a = Tabs("sopra"); a.open(*a.docs[:2]); time.sleep(3)
    def save_as(p):
        a.key("ctrl+shift+s"); end = time.time() + 8
        while not a.modals() and time.time() < end: time.sleep(.2)
        h = a.modals()[0]; time.sleep(.8); found = []
        @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
        def cb(c, _):
            b = ctypes.create_unicode_buffer(40); u.GetClassNameW(c, b, 40)
            if b.value == "Edit" and u.IsWindowVisible(c): found.append(c)
            return True
        u.EnumChildWindows(h, cb, 0); t = ctypes.create_unicode_buffer(str(p)); u.SendMessageW(found[0], 0xC, 0, ctypes.addressof(t)); time.sleep(.3); u.PostMessageW(h, 0x111, 1, 0); time.sleep(1.2)
        # Windows chiede se sostituire: si risponde di sì
        for m in a.modals():
            if m != h: u.PostMessageW(m, 0x111, 6, 0); u.PostMessageW(m, 0x466, 6, 0)
        time.sleep(2)
    front = a.session()["windows"][0]["active"]; other = a.docs[1 - front]; before = other.read_bytes()
    a.mark(); save_as(other); a.shot().save(a.dir / "rifiuto.png"); check(a, "non scrive su un file aperto in un'altra scheda", not a.modals() and other.read_bytes() == before)
    free = a.dir / "libero.pdf"; save_as(free); check(a, "con un nome libero salva", free.exists() and free.stat().st_size > 500); a.kill()

def scorri():
    """Barra di scorrimento: si trascina fino in fondo, si preme a metà; accanto dice la pagina."""
    a = Tabs("scorri"); f = a.dir / "lungo.pdf"; make(f, "Lungo", 200); a.open(f); a.place(a.h, 40, 40, 1400, 900); time.sleep(1); y = lambda: a.state()["windows"][0]["tabs"][0]["scroll"][1]
    b = lambda: next(e for e in a.items() if e["nome"] == "Scorri il documento"); e = b(); x = e["x"] + e["w"] / 2; a.shot().save(a.dir / "aperto.png"); check(a, "la barra c'è", e["h"] > 200)
    a.over(x, e["y"] + e["h"] / 2); a.click(x, e["y"] + e["h"] / 2); time.sleep(.6); a.shot().save(a.dir / "meta.png"); mid = y(); p = (x, e["y"] + e["h"] / 2)
    a.drag(p, (x + 90, e["y"] + e["h"] + 200), "trascinata.png"); end = y(); print("     ", mid, end); check(a, "un clic porta a metà, trascinando si arriva in fondo", 0.45 < mid / end < 0.55); a.drag((x, e["y"] + e["h"] - 10), (x, e["y"] - 100)); check(a, "e si torna in cima", y() < 5); a.kill()

def comprimi():
    """I pannelli di lato sono alti quanto serve, si comprimono in una fila di icone e da lì si riaprono."""
    a = Tabs("comprimi"); a.open(a.docs[0]); a.place(a.h, 40, 40, 1400, 900); lay = lambda: a.state()["windows"][0]["layout"]; r = a.rect(); high = r.bottom - r.top
    side = lambda n, right: next((e for e in sorted(a.items(), key=lambda e: e["x"], reverse=right) if e["nome"] == n), None); mid = lambda e: (e["x"] + e["w"] / 2, e["y"] + e["h"] / 2)
    def go(e): a.over(*mid(e)); a.click(*mid(e)); time.sleep(.7)
    p = side("Documento", True); check(a, "il pannello non occupa tutta l'altezza", p and p["h"] < high * .8)
    go(side("Comprimi il pannello", False)); go(side("Comprimi il pannello", True)); a.shot().save(a.dir / "compressi.png"); l = lay(); check(a, "compressi tutti e due", not l["left"] and not l["right"]); both = [e for e in a.items() if e["nome"] == "Apri il pannello"]; check(a, "resta il comando per riaprirli", len(both) == 2)
    go(side("Apri il pannello", False)); go(side("Proprietà", True)); l = lay(); a.shot().save(a.dir / "riaperti.png"); check(a, "si riaprono, anche da un'icona", l["left"] and l["right"])
    g = side("Altezza del pannello", False); a.drag(mid(g), (mid(g)[0], r.top + 420)); h = lay()["left_height"]; a.shot().save(a.dir / "basso.png"); check(a, "l'altezza si sceglie trascinando il fondo", 160 <= h < 420); a.kill()

def segni():
    """Un punto da censurare si toglie in ogni modo in cui ci si aspetta, e segue la sua pagina."""
    a = Tabs("segni"); a.open(a.docs[0], wait=4.5); a.key("alt+7"); time.sleep(.8); r = a.rect(); before = a.docs[0].read_bytes()
    marks = lambda: a.state()["windows"][0]["tabs"][0]["marks"]
    for _ in range(8):
        bar = next((e for e in a.items() if e["tipo"] == "ToolBar"), None)
        if bar: break
        time.sleep(1); a.key("alt+7")
    x, y = bar["x"] + bar["w"] / 2, bar["y"] + 330
    def draw(k=0): a.press("Segna un'area da censurare"); a.drag((x - 120, y + 90 * k), (x + 60, y + 60 + 90 * k)); a.key("esc"); time.sleep(.3)
    def pick(k=0): a.over(x - 30, y + 30 + 90 * k); a.click(x - 30, y + 30 + 90 * k); time.sleep(.5)
    draw(); check(a, "area segnata", len(marks()) == 1); pick(); a.shot().save(a.dir / "scelto.png"); a.key("delete"); check(a, "clic e Canc la tolgono", marks() == [])
    a.key("ctrl+z"); check(a, "Annulla la rimette", len(marks()) == 1); a.key("ctrl+y"); check(a, "Ripeti la toglie di nuovo", marks() == []); a.key("ctrl+z"); time.sleep(.3)
    pick(); a.press("Togli il segno"); check(a, "si toglie dal pulsante accanto", marks() == [])
    draw(); draw(1); draw(2); check(a, "tre aree", len(marks()) == 3); a.press("Togli questo segno"); a.shot().save(a.dir / "pannello.png"); check(a, "si toglie dal pannello", len(marks()) == 2)
    c = a.client(x - 30, y + 210); u.PostMessageW(a.h, 0x200, 0, lp(*c)); u.PostMessageW(a.h, 0x204, 2, lp(*c)); time.sleep(.05); u.PostMessageW(a.h, 0x205, 0, lp(*c)); time.sleep(.6); a.shot().save(a.dir / "menu.png")
    e = next((e for e in a.items() if e["tipo"] == "MenuItem" and e["nome"].startswith("Togli questo")), None); check(a, "si toglie con il tasto destro", e is not None)
    if e: p = (e["x"] + e["w"] / 2, e["y"] + e["h"] / 2); a.over(*p); a.click(*p)
    left = marks(); check(a, "ne resta una", len(left) == 1); a.press("Togli tutti i segni"); check(a, "tutte insieme", marks() == []); a.key("ctrl+z"); check(a, "e si torna indietro", marks() == left)
    check(a, "il file non è stato toccato", a.docs[0].read_bytes() == before)
    a.palette("Sposta le pagine avanti"); time.sleep(1.2); a.shot().save(a.dir / "spostata.png"); m = marks(); check(a, f"spostando la pagina il segno la segue {[x[0] for x in m]}", len(m) == 1 and m[0][0] == 1 and m[0][1] == left[0][1]); a.key("ctrl+z"); time.sleep(1); check(a, "e torna con lei", [x[0] for x in marks()] == [0])
    a.key("ctrl+s"); time.sleep(1.5); check(a, "salvando resta sulla sua pagina", [x[0] for x in marks()] == [0])
    a.key("home"); time.sleep(.4); a.palette("Elimina le pagine"); time.sleep(1.2); a.shot().save(a.dir / "eliminata.png"); m = marks(); check(a, f"eliminando la pagina il segno se ne va, non passa a un\x27altra {m}", m == []); a.kill()

ALL = [ordine, chiudi, molte, coppia, aree, gemelle, pigre, fuori, pagina, finestre, esci, pannelli, ambienti, passa, sopra, scorri, comprimi, segni]
for k in sys.argv[4:] or [f.__name__ for f in ALL]: globals()[k]()
sys.exit(not ok)
