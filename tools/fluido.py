"""Misura la fluidità dello scorrimento sul programma vero.
Uso: fluido.py <turboPDF.exe> <file.pdf> [solid|mica|glass ...]   Il programma va compilato con -Release.
Scorre con la rotella per 5 secondi e legge i tempi dei fotogrammi che il programma scrive con TURBOPDF_TEMPI."""
import ctypes, json, os, subprocess, sys, tempfile, time
from ctypes import wintypes as w
u = ctypes.windll.user32; ctypes.windll.shcore.SetProcessDpiAwareness(2); ctypes.windll.winmm.timeBeginPeriod(1)
u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
u.SetWindowPos.argtypes = [w.HWND, w.HWND] + [ctypes.c_int] * 4 + [w.UINT]
lp = lambda x, y: (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)

def window(pid):
    out = []
    @ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
    def cb(h, _):
        p = w.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p)); t = ctypes.create_unicode_buffer(200); u.GetWindowTextW(h, t, 200)
        if p.value == pid and u.IsWindowVisible(h) and t.value.endswith('turboPDF'): out.append(h)
        return True
    u.EnumWindows(cb, 0)
    return out[0] if out else None

exe, pdf, looks = sys.argv[1], os.path.abspath(sys.argv[2]), sys.argv[3:] or ['solid', 'mica', 'glass']
for look in looks:
    d = tempfile.mkdtemp(); json.dump(dict(material=look, theme='light', welcomed=True), open(d + '/settings.json', 'w')); log = open(d + '/log.txt', 'w+')
    p = subprocess.Popen([exe, pdf], env={**os.environ, 'TURBOPDF_CONFIG_DIR': d, 'TURBOPDF_TEMPI': '1'}, stdout=log, stderr=subprocess.STDOUT)
    try:
        h = None
        while not h: time.sleep(.05); h = window(p.pid)
        time.sleep(3.5); u.SetWindowPos(h, -1, 0, 0, 0, 0, 0x13); time.sleep(.4)  # coperta, Windows la rallenterebbe
        r = w.RECT(); u.GetWindowRect(h, ctypes.byref(r)); x, y = (r.right - r.left) * .5, (r.bottom - r.top) * .55
        u.PostMessageW(h, 0x200, 0, lp(x, y)); log.flush(); start = os.path.getsize(d + '/log.txt'); end = time.time() + 5
        while time.time() < end: u.PostMessageW(h, 0x20A, (-120 & 0xFFFF) << 16, lp(r.left + x, r.top + y)); time.sleep(.016)
        time.sleep(.2)
        all_ = open(d + '/log.txt', 'rb').read().decode('utf-8', 'replace'); t = [tuple(map(float, l.split()[1:])) for l in all_[start:].splitlines() if l.startswith('TEMPO')][3:]
        if len(t) < 50: sys.exit(f'{look}: solo {len(t)} fotogrammi, inizio {start} di {len(all_)}: ' + all_[-300:])
        gap = sorted(a for a, *_ in t); own = sorted(x[1] for x in t); made = sorted(x[2] for x in t); q = lambda v, k: v[min(len(v) - 1, int(len(v) * k))]
        print(f"{look}: {len(t)} fotogrammi, {len(t) / 5:.0f} al secondo; intervallo mediano {q(gap, .5):.1f} ms, 95% {q(gap, .95):.1f}, 99% {q(gap, .99):.1f}, peggiore {gap[-1]:.1f}; oltre 33 ms: {sum(g > 33 for g in gap)}; per fotogramma {q(own, .5):.1f} ms, di cui composizione {q(made, .5):.1f}")
    finally:
        p.kill(); p.wait(); log.close()
