"""File ostili contro il motore: annidamenti, bombe di compressione, cicli, lunghezze false, file tagliati o alterati. Il programma può rifiutarli, non può cadere né prendersi tutta la memoria.
Uso: ostili.py <cartella con turbopdf-cli.exe> <cartella di lavoro> [quanti alterati, 120]   Uno o due minuti: le bombe aspettano il tempo massimo del motore."""
import ctypes, pathlib, random, subprocess, sys, time, zlib
from concurrent.futures import ThreadPoolExecutor
CLI, OUT = pathlib.Path(sys.argv[1]).absolute() / "turbopdf-cli.exe", pathlib.Path(sys.argv[2]).absolute(); N = int(sys.argv[3]) if len(sys.argv) > 3 else 120
OUT.mkdir(parents=True, exist_ok=True); GIGA = 1 << 30; LIMIT, SECONDS = 3 * GIGA, 80

def pdf(objs, root=1, extra=b""):
    out, at = bytearray(b"%PDF-1.7\n"), []
    for n, o in enumerate(objs, 1): at.append(len(out)); out += b"%d 0 obj\n" % n + o + b"\nendobj\n"
    x = len(out); out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(objs) + 1) + b"".join(b"%010d 00000 n \n" % a for a in at)
    return bytes(out + b"trailer<</Size %d/Root %d 0 R%s>>\nstartxref\n%d\n%%%%EOF" % (len(objs) + 1, root, extra, x))
def stream(b, d=b"", squeeze=True): b = zlib.compress(b, 9) if squeeze else b; return b"<<%s%s/Length %d>>stream\n" % (d, b"/Filter/FlateDecode" if squeeze else b"", len(b)) + b + b"\nendstream"
def page(content, res=b"<</Font<</F 5 0 R>>>>", more=(), kids=b"3 0 R", cat=b"", pg=b""):
    return pdf([b"<</Type/Catalog/Pages 2 0 R%s>>" % cat, b"<</Type/Pages/Count 1/Kids[%s]>>" % kids, b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources%s%s>>" % (res, pg), content, b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>", *more])
TEXT = b"BT /F 24 Tf 72 700 Td (Testo di prova) Tj ET"; zeros = b" " * (64 << 20)
def bomb(layers, giga):
    c = zlib.compressobj(9); b = b"".join(c.compress(zeros) for _ in range(giga * 16)) + c.flush()
    for _ in range(layers - 1): b = zlib.compress(b, 9)
    return b"<</Filter[%s]/Length %d>>stream\n" % (b"/FlateDecode" * layers, len(b)) + b + b"\nendstream"
big = bomb(2, 6)
CASES = {
    "sano": page(stream(TEXT)),
    "array_annidati": page(stream(TEXT), pg=b"/X" + b"[" * 200000 + b"]" * 200000),
    "dizionari_annidati": page(stream(TEXT), pg=b"/X" + b"<</A" * 100000 + b" 1" + b">>" * 100000),
    "testo_annidato": page(stream(b"BT /F 9 Tf " + b"[" * 300000 + b"]" * 300000 + b" TJ ET")),
    "parentesi": page(stream(b"BT /F 9 Tf " + b"(" * 500000 + b" Tj ET")),
    "q_annidati": page(stream(b"q " * 1000000 + TEXT)),
    "bomba_contenuto": page(big),
    "bomba_metadati": page(stream(TEXT), cat=b"/Metadata 6 0 R", more=[big.replace(b"<<", b"<</Type/Metadata/Subtype/XML", 1)]),
    "pagine_in_ciclo": page(stream(TEXT), kids=b"2 0 R 3 0 R"),
    "genitore_in_ciclo": page(stream(TEXT)).replace(b"/Type/Pages/Count 1", b"/Type/Pages/Parent 2 0 R/Count 1"),
    "bomba_oggetti": page(stream(TEXT), more=[big.replace(b"<<", b"<</Type/ObjStm/N 1/First 4", 1)]),
    "form_in_ciclo": page(stream(b"/X Do"), res=b"<</XObject<</X 6 0 R>>>>", more=[stream(b"/X Do", b"/Type/XObject/Subtype/Form/BBox[0 0 9 9]/Resources<</XObject<</X 6 0 R>>>>")]),
    "indice_in_ciclo": page(stream(TEXT), cat=b"/Outlines 6 0 R", more=[b"<</First 7 0 R/Last 7 0 R/Count 1>>", b"<</Title(a)/Parent 6 0 R/Next 7 0 R/First 7 0 R/Last 7 0 R>>"]),
    "lunghezza_in_ciclo": page(b"<</Length 4 0 R>>stream\nx\nendstream"),
    "riferimento_a_se": page(stream(TEXT), more=[b"6 0 R"], pg=b"/Rotate 6 0 R/Annots 6 0 R"),
    "conteggio_falso": page(stream(TEXT)).replace(b"/Count 1", b"/Count 2147483647"),
    "pagina_enorme": page(stream(TEXT)).replace(b"595 842", b"99999999999 99999999999"),
    "misure_impossibili": page(stream(TEXT)).replace(b"0 0 595 842", b"1e38 -1e38 1e-45 0"),
    "immagine_falsa": page(stream(b"q 500 0 0 500 0 0 cm /I Do Q"), res=b"<</XObject<</I 6 0 R>>>>", more=[stream(b"x", b"/Type/XObject/Subtype/Image/Width 2147483647/Height 2147483647/BitsPerComponent 8/ColorSpace/DeviceRGB")]),
    "xref_lontano": page(stream(TEXT)).replace(b"startxref\n", b"startxref\n9999999999"),
    "tabella_falsa": page(stream(TEXT)).replace(b"xref\n0 6", b"xref\n0 4294967295"),
    "vuoto": b"", "solo_testa": b"%PDF-1.7\n", "rumore": random.Random(1).randbytes(200000),
}
def altered(i):
    r = random.Random(i); b = bytearray(CASES["sano" if i % 3 else "indice_in_ciclo"])
    if i % 5 == 0: return bytes(b[: r.randrange(10, len(b))])
    for _ in range(r.randrange(1, 14)): b[r.randrange(len(b))] = r.randrange(256)
    return bytes(b)
CASES.update({f"alterato_{i:03}": altered(i) for i in range(N)})

class Mem(ctypes.Structure): _fields_ = [("cb", ctypes.c_uint32), ("faults", ctypes.c_uint32)] + [(f"m{i}", ctypes.c_size_t) for i in range(9)]
def run(name, args):
    t = time.time(); p = subprocess.Popen([str(CLI), *map(str, args)], stdout=subprocess.DEVNULL, stderr=subprocess.PIPE); top, why = 0, None; m = Mem(); m.cb = ctypes.sizeof(m)
    err = []; import threading; th = threading.Thread(target=lambda: err.append(p.stderr.read())); th.start()
    while p.poll() is None:
        if ctypes.windll.psapi.GetProcessMemoryInfo(ctypes.c_void_p(int(p._handle)), ctypes.byref(m), m.cb): top = max(top, m.m7)
        if top > LIMIT: why = f"più di {LIMIT / GIGA:.0f} GB"
        elif time.time() - t > SECONDS: why = f"più di {SECONDS} s"
        if why: p.kill(); break
        time.sleep(.02)
    p.wait(); th.join()
    if not why and (p.returncode & 0xFFFFFFFF) > 0xFF: why = f"caduto, 0x{p.returncode & 0xFFFFFFFF:X}"
    if not why and b"panicked" in (err[0] or b""): why = "panico: " + err[0].decode("utf8", "replace").splitlines()[0][:140]
    return name, args[0], why, top
work = []
for n, b in CASES.items():
    f = OUT / f"{n}.pdf"; f.write_bytes(b); d = OUT / "esiti"; d.mkdir(exist_ok=True)
    acts = [["info", f], ["testo", f], ["disegna", f, "--in", d, "--dpi", 50]]
    if not n.startswith("alterato"): acts += [["pagine", f, "--out", d / f"{n}.pdf", "--ruota", 90], ["comprimi", f, "--in", d], ["indice", f], ["commenti", f], ["campi", f]]
    else: acts = [acts[int(n[-3:]) % 3], ["pagine", f, "--out", d / f"{n}.pdf", "--ruota", 90]]
    work += [(n, a) for a in acts]
with ThreadPoolExecutor(3) as x: got = list(x.map(lambda w: run(*w), work))
bad = [g for g in got if g[2]]
for n, a, why, top in bad: print(f"MALE  {n} · {a}: {why} (picco {top >> 20} MB)")
print(f"{len(got)} prove, {len(bad)} cadute"); sys.exit(bool(bad))
