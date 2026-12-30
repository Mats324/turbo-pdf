"""Interrompe turboPDF nei modi peggiori e controlla che il lavoro torni. Mai sui documenti dell'utente.
Uso: imprevisti.py <cartella con turboPDF.exe> <pdf di prova> <cartella di lavoro> [prova...]
Avvia copie sue, con preferenze sue, e ferma solo quelle."""
import json, os, pathlib, shutil, subprocess, sys, time
sys.stdout.reconfigure(encoding="utf-8")
EXE, PDF, BASE = pathlib.Path(sys.argv[1]).absolute(), pathlib.Path(sys.argv[2]).absolute(), pathlib.Path(sys.argv[3]).absolute()
GUIDA = pathlib.Path(__file__).with_name("guida.py")

class App:
    def __init__(self, name):
        self.dir = BASE / name; shutil.rmtree(self.dir, ignore_errors=True); (self.dir / "cfg").mkdir(parents=True)
        self.cfg = self.dir / "cfg"; self.p = None
        (self.cfg / "settings.json").write_text(json.dumps({"welcomed": True, "theme": "light"}))
        self.docs = []
        for n in "abc": f = self.dir / f"{n}.pdf"; shutil.copy(PDF, f); self.docs.append(f)
    def start(self, *a, wait=3.0):
        env = {**os.environ, "TURBOPDF_CONFIG_DIR": str(self.cfg), "RUST_LOG": "warn"}
        self.p = subprocess.Popen([EXE / "turboPDF.exe", *map(str, a)], env=env, stdout=open(self.dir / "log.txt", "a"), stderr=subprocess.STDOUT, creationflags=0x208); time.sleep(wait)
    def do(self, *c):
        r = subprocess.run([sys.executable, GUIDA, f"pid:{self.p.pid}", *c], capture_output=True, text=True, encoding="utf-8")
        if r.returncode: raise SystemExit(f"{self.dir.name}: {r.stdout}{r.stderr}")
    def premi(self, name):
        """Clic su un controllo per nome, dovunque sia."""
        import ctypes; from ctypes import wintypes as w
        r = subprocess.run(["pwsh", "-NoProfile", "-File", str(GUIDA.with_name("elementi.ps1")), str(self.p.pid)], capture_output=True, text=True, encoding="utf-8"); l = json.loads(r.stdout or "[]")
        e = next(e for e in l if e["nome"].startswith(name)); win = next(e for e in l if e["tipo"] == "TitleBar"); self.do(f"schermo-clic:{e['x'] + e['w'] / 2},{e['y'] + e['h'] / 2}")
    def foto(self, n): self.do(f"foto:{self.dir / n}.png")
    def kill(self): subprocess.run(["taskkill", "/F", "/T", "/PID", str(self.p.pid)], capture_output=True); self.p.wait(); time.sleep(.4)
    def ended(self, s=8):
        try: self.p.wait(s); return True
        except subprocess.TimeoutExpired: return False
    def edit(self): self.do("tasto:ctrl+a", "attendi:500", "tasto:ctrl+k", "attendi:300", "scrivi:Evidenzia", "attendi:300", "tasto:enter")
    def session(self): return json.loads((self.cfg / "session.json").read_text(encoding="utf-8"))
    def tabs(self): return [t for w in self.session()["windows"] for t in w["tabs"]]
    def drafts(self): return sorted((self.cfg / "recupero").glob("*.json"))
    def noted(self, i): return b"/Highlight" in self.docs[i].read_bytes()

ok = True
def check(app, what, v):
    global ok; ok &= bool(v); print(f"{'bene' if v else 'MALE'}  {app.dir.name}: {what}")
def names(a): return [pathlib.Path(t["path"]).stem for t in a.tabs()]

def blocco():
    a = App("blocco"); a.start(*a.docs); time.sleep(3); before = a.docs[2].read_bytes()
    a.edit(); time.sleep(2.5); check(a, "copia scritta entro 3 secondi", len(a.drafts()) == 1); a.kill()
    check(a, "l'originale non è cambiato", a.docs[2].read_bytes() == before)
    a.start(); time.sleep(2.2); a.foto("ripreso")
    check(a, "tre schede nello stesso ordine", names(a) == ["a", "b", "c"]); check(a, "le modifiche sono attaccate alla loro scheda", [bool(t["draft"]) for t in a.tabs()] == [False, False, True])
    a.do("tasto:ctrl+s", "attendi:1500"); check(a, "salvate al loro posto, originale in testa", a.noted(2) and a.docs[2].read_bytes().startswith(before))
    time.sleep(1.2); check(a, "la copia sparisce dopo il salvataggio", not a.drafts()); a.kill()

def posto():
    a = App("posto"); a.start(*a.docs, wait=2.5); a.do("misura:1000,700", "tasto:ctrl+tab", "ruota:600,400,-12", "attendi:300"); a.do("chiudi:")
    check(a, "si chiude da sola", a.ended()); s = a.session()["windows"][0]
    a.start(); time.sleep(2.2); n = a.session()["windows"][0]
    check(a, "finestra, scheda attiva e punto di lettura", all(abs(x - y) < 2 for x, y in zip(s["bounds"], n["bounds"])) and s["active"] == n["active"] == 0 and s["tabs"][0]["scroll"][1] > 300 and abs(s["tabs"][0]["scroll"][1] - n["tabs"][0]["scroll"][1]) < 2)
    print("     ", s["bounds"], n["bounds"], s["active"], n["active"], [t["scroll"] for t in s["tabs"]], [t["scroll"] for t in n["tabs"]])
    a.kill()

def spegnimento():
    a = App("spegnimento"); a.start(*a.docs[:1]); a.edit(); a.do("finesessione:"); a.kill()
    check(a, "copia pronta prima dello spegnimento", len(a.drafts()) == 1 and a.tabs()[0]["draft"]); a.start(); a.do("tasto:ctrl+s", "attendi:1500"); check(a, "modifica salvata dopo il riavvio", a.noted(0)); a.kill()

def chiusura():
    a = App("chiusura"); a.start(*a.docs[:2]); a.edit(); a.do("attendi:300", "chiudi:", "attendi:600"); a.foto("domanda")
    check(a, "non si chiude senza chiedere", a.p.poll() is None)
    a.premi("Continua"); check(a, "«Salva tutto e chiudi» salva ed esce", a.ended() and a.noted(1) and not a.drafts()); check(a, "le schede restano per la prossima volta", names(a) == ["a", "b"])

def dopo():
    a = App("dopo"); a.start(*a.docs[:2]); before = a.docs[1].read_bytes(); a.edit(); a.do("chiudi:", "attendi:600"); a.premi("Chiudi e riprendi"); a.foto("scelta"); a.premi("Continua")
    check(a, "«Riprendi la prossima volta» esce senza toccare il file", a.ended() and a.docs[1].read_bytes() == before and len(a.drafts()) == 1); a.start(); time.sleep(2); check(a, "e riprende", names(a) == ["a", "b"] and a.tabs()[1]["draft"])
    a.do("chiudi:", "attendi:600"); a.premi("Chiudi senza salvare"); a.premi("Continua"); check(a, "«Senza salvare» esce e non lascia copie", a.ended() and a.docs[1].read_bytes() == before and not a.drafts()); a.start(); time.sleep(2); a.foto("pulito"); check(a, "e non riporta modifiche scartate", names(a) == ["a", "b"] and not a.tabs()[1]["draft"]); a.kill()

def finestre():
    a = App("finestre"); a.start(*a.docs); a.do("tasto:ctrl+k", "attendi:300", "scrivi:Sposta la scheda", "attendi:400"); a.foto("palette"); a.do("tasto:enter", "attendi:3500"); w = [len(x["tabs"]) for x in a.session()["windows"]]; a.kill()
    a.start(); time.sleep(2.5); check(a, f"due finestre con le loro schede {w}", len(w) == 2 and [len(x["tabs"]) for x in a.session()["windows"]] in (w, w[::-1])); a.kill()

def spostato():
    a = App("spostato"); a.start(*a.docs); time.sleep(2.2); a.edit(); time.sleep(2.5); a.kill(); a.docs[0].unlink(); a.docs[2].unlink()
    a.start(); time.sleep(2.2); a.foto("mancanti"); check(a, "file spariti: resta aperto, le schede restano al loro posto e tornano le modifiche", names(a) == ["a", "b", "c"] and a.tabs()[2]["draft"]); a.do("tasto:ctrl+s", "attendi:800"); a.foto("salva"); check(a, "non finge di aver salvato", len(a.drafts()) == 1 and not a.docs[2].exists()); a.kill()

def campo():
    form = PDF.with_name("irs1040.pdf")
    if not form.exists(): return print("      campo: manca irs1040.pdf accanto al pdf di prova")
    a = App("campo"); d = a.docs[0]; shutil.copy(form, d); cli = EXE / "turbopdf-cli.exe"
    has = lambda t: t in subprocess.run([cli, "campi", d], capture_output=True, text=True, encoding="utf-8").stdout
    a.start(d); a.do("tasto:alt+6", "attendi:1200", "clic:545,276", "attendi:300", "scrivi:Primo", "tasto:ctrl+s", "attendi:1500"); a.foto("salvato"); check(a, "Salva mentre si scrive in un campo: il testo è nel file", has("Primo"))
    a.do("clic:890,276", "attendi:300", "scrivi:Secondo", "chiudi:", "attendi:1200"); a.foto("chiusura"); check(a, "chiudere mentre si scrive in un campo chiede di salvare", a.p.poll() is None)
    a.premi("Continua"); check(a, "e salva anche quel campo", a.ended() and has("Secondo"))

def firmato():
    signed = PDF.with_name("fips197_signed.pdf")
    if not signed.exists(): return print("      firmato: manca fips197_signed.pdf accanto al pdf di prova")
    a = App("firmato"); d = a.docs[0]; shutil.copy(signed, d); before = d.read_bytes()
    a.start(d); a.do("tasto:ctrl+k", "attendi:300", "scrivi:Pulisci metadati", "attendi:300", "tasto:enter", "attendi:1500", "chiudi:", "attendi:600"); a.premi("Continua"); time.sleep(1); a.foto("avviso")
    check(a, "chiudendo con «Salva» non si rompe una firma senza dirlo", a.p.poll() is None and d.read_bytes() == before); time.sleep(1.5); a.kill()
    a.start(); check(a, "e le modifiche ci sono ancora", len(a.drafts()) == 1); a.kill()

def censura():
    a = App("censura"); a.start(a.docs[0]); a.do("tasto:ctrl+a", "attendi:500", "tasto:ctrl+k", "attendi:300", "scrivi:Segna il testo da cens", "attendi:300", "tasto:enter", "attendi:2500"); n = len(a.tabs()[0]["marks"]); a.kill()
    a.start(); time.sleep(2.2); check(a, f"le {n} aree segnate tornano", n > 0 and len(a.tabs()[0]["marks"]) == n); a.do("tasto:ctrl+w", "attendi:600"); a.foto("domanda"); check(a, "chiudere la scheda avvisa che non sono censurate", names(a) == ["a"]); a.kill()

def preferenze():
    a = App("preferenze"); a.start(wait=2); a.do("tasto:ctrl+shift+l", "chiudi:"); a.ended()
    first = json.loads((a.cfg / "settings.json").read_text(encoding="utf-8")); check(a, "scelta fatta e chiuso subito: resta", first["theme"] == "dark")
    (a.cfg / "settings.json").write_bytes(b"\0" * 400); a.start(wait=2); a.do("chiudi:"); check(a, "file delle preferenze rovinato: parte lo stesso e lo mette da parte", a.ended() and (a.cfg / "settings.illeggibile.json").exists())

def ripetuti():
    a = App("ripetuti"); a.start(*a.docs); time.sleep(2); a.kill()
    for _ in range(2): a.start(wait=1.5); a.kill()
    a.start(); a.foto("domanda"); check(a, "dopo più blocchi chiede, senza riaprire", a.session()["starts"] >= 3 and names(a) == ["a", "b", "c"]); a.premi("Continua"); time.sleep(3.5); check(a, "e poi riapre", names(a) == ["a", "b", "c"]); a.kill()

def senza_copia():
    a = App("senza_copia"); (a.cfg / "recupero").write_text("occupato"); a.start(*a.docs[:1]); a.edit(); time.sleep(2.5); a.foto("avviso"); check(a, "lavora anche se la copia non si può scrivere", a.p.poll() is None); a.kill()

def protetto():
    a = App("protetto"); cli = EXE / "turbopdf-cli.exe"; d = a.docs[0]
    subprocess.run([cli, "proteggi", d, "--apri", "prova", "--in", a.dir / "p"], check=True, capture_output=True); f = next((a.dir / "p").glob("*.pdf")); shutil.copy(f, d); before = d.read_bytes()
    a.start(d); a.do("scrivi:prova", "tasto:enter", "attendi:1500"); a.edit(); time.sleep(3)
    copies = list((a.cfg / "recupero").glob("*.pdf")); check(a, "anche un file con password ha la sua copia, cifrata", len(copies) == 1 and b"/Encrypt" in copies[0].read_bytes()); a.kill()
    a.start(); a.foto("password"); a.do("scrivi:prova", "tasto:enter", "attendi:2500"); a.foto("ripreso"); a.do("tasto:ctrl+s", "attendi:1500"); check(a, "ripreso con la password e salvato", d.read_bytes() != before and d.read_bytes().startswith(before) and not a.drafts()); a.kill()

def unisci():
    a = App("unisci"); a.start("--azione", "unisci", *a.docs[:2]); a.foto("dialogo"); check(a, "«Unisci» dal tasto destro a programma chiuso", a.p.poll() is None); a.kill()

def salvataggio():
    a = App("salvataggio"); src = a.docs[0]; good = src.read_bytes(); cli = EXE / "turbopdf-cli.exe"; cut = 0; whole = True
    t = time.time(); subprocess.run([cli, "pagine", src, "--ruota", "90", "--out", src], check=True, capture_output=True); one = time.time() - t
    for i in range(24):
        p = subprocess.Popen([cli, "pagine", src, "--ruota", "90", "--out", src], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL); time.sleep(one * (.2 + i * .06))
        if p.poll() is None: p.kill(); cut += 1
        p.wait(); b = src.read_bytes(); whole &= b[:5] == b"%PDF-" and b.rstrip().endswith(b"%%EOF") and subprocess.run([cli, "info", src], capture_output=True).returncode == 0
    check(a, f"file sempre intero con {cut} interruzioni su 24", whole and 3 < cut < 24)

ALL = [blocco, posto, spegnimento, chiusura, dopo, finestre, spostato, campo, firmato, censura, preferenze, ripetuti, senza_copia, protetto, unisci, salvataggio]
for f in ALL:
    if not sys.argv[4:] or f.__name__ in sys.argv[4:]: f()
sys.exit(not ok)
