"""Guida la finestra di turboPDF senza toccare mouse e tastiera dell'utente.
Uso: guida.py <titolo | pid:numero> comando... Con turboPDF già aperto dall'utente usare sempre il pid.   comandi: foto:<file> clic:x,y destro:x,y doppio:x,y trascina:x,y,x2,y2 ruota:x,y,scatti tasto:ctrl+k scrivi:<testo> chiudi: finesessione: attendi:<ms>"""
import ctypes, sys, time
from ctypes import wintypes as w
from PIL import Image
sys.stdout.reconfigure(encoding="utf-8")
u, g = ctypes.windll.user32, ctypes.windll.gdi32
ctypes.windll.shcore.SetProcessDpiAwareness(2)
u.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]; u.PrintWindow.argtypes = [w.HWND, w.HDC, w.UINT]
g.CreateCompatibleDC.restype = w.HDC; g.CreateCompatibleDC.argtypes = [w.HDC]; g.CreateCompatibleBitmap.restype = w.HBITMAP; g.CreateCompatibleBitmap.argtypes = [w.HDC, ctypes.c_int, ctypes.c_int]
g.SelectObject.argtypes = [w.HDC, w.HGDIOBJ]; u.GetWindowDC.restype = w.HDC; g.GetDIBits.argtypes = [w.HDC, w.HBITMAP, w.UINT, w.UINT, ctypes.c_void_p, ctypes.c_void_p, w.UINT]
found = []
@ctypes.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
def cb(h, _):
    b = ctypes.create_unicode_buffer(300); u.GetWindowTextW(h, b, 300)
    c = ctypes.create_unicode_buffer(100); u.GetClassNameW(h, c, 100)
    p = w.DWORD(); u.GetWindowThreadProcessId(h, ctypes.byref(p))
    mine = p.value == int(sys.argv[1][4:]) and b.value.endswith('turboPDF') if sys.argv[1].startswith('pid:') else sys.argv[1] in b.value
    if mine and u.IsWindowVisible(h) and 'Chrome' not in c.value and 'Cabinet' not in c.value: found.append((h, b.value, c.value))
    return True
u.EnumWindows(cb, 0)
if not found: sys.exit('finestra non trovata')
h = found[0][0]
if u.IsIconic(h): u.ShowWindow(h, 4); time.sleep(.6)  # senza togliere il fuoco a chi sta lavorando
def lp(x, y): return (int(y) & 0xFFFF) << 16 | (int(x) & 0xFFFF)
def post(m, a, b): u.PostMessageW(h, m, a, b); time.sleep(.012)
def move(x, y, k=0): post(0x200, k, lp(x, y))
VK = dict(ctrl=0x11, shift=0x10, alt=0x12, enter=13, esc=27, tab=9, delete=0x2E, home=0x24, end=0x23, down=0x28, up=0x26, pagedown=0x22, pageup=0x21, f11=0x7A, f3=0x72, f6=0x75, space=32)
VK.update({"left": 0x25, "right": 0x27}); VK.update({'+': 0xBB, '-': 0xBD, ',': 0xBC})
for a in sys.argv[2:]:
    k, _, v = a.partition(':')
    if k == 'foto':
        r = w.RECT(); u.GetWindowRect(h, ctypes.byref(r)); W, H = r.right - r.left, r.bottom - r.top
        d = u.GetWindowDC(h); m = g.CreateCompatibleDC(d); b = g.CreateCompatibleBitmap(d, W, H); g.SelectObject(m, b); u.PrintWindow(h, m, 2)
        bi = (ctypes.c_uint32 * 10)(40, W, (-H) & 0xFFFFFFFF, 1 | 32 << 16, 0, 0, 0, 0, 0, 0); buf = ctypes.create_string_buffer(W * H * 4); g.GetDIBits(m, b, 0, H, buf, bi, 0)
        Image.frombuffer('RGB', (W, H), buf, 'raw', 'BGRX', 0, 1).save(v); print(v, W, H)
    elif k == 'destro':
        x, y = map(float, v.split(',')); move(x, y); post(0x204, 2, lp(x, y)); post(0x205, 0, lp(x, y)); time.sleep(.3)
    elif k in ('clic', 'doppio'):
        x, y = map(float, v.split(',')); move(x, y); post(0x201, 1, lp(x, y)); post(0x202, 0, lp(x, y))
        if k == 'doppio': post(0x201, 1, lp(x, y)); post(0x202, 0, lp(x, y))
        time.sleep(.15)
    elif k == 'trascina':
        p = list(map(float, v.split(','))); move(p[0], p[1]); post(0x201, 1, lp(p[0], p[1]))
        for i in range(1, 13): move(p[0] + (p[2] - p[0]) * i / 12, p[1] + (p[3] - p[1]) * i / 12, 1)
        post(0x202, 0, lp(p[2], p[3])); time.sleep(.2)
    elif k == 'ruota':
        x, y, n = map(float, v.split(',')); r = w.RECT(); u.GetWindowRect(h, ctypes.byref(r)); move(x, y)
        for _ in range(int(abs(n))): post(0x20A, ((120 if n > 0 else -120) & 0xFFFF) << 16, lp(r.left + x, r.top + y))
        time.sleep(.4)
    elif k == 'tasto':
        # i tasti modificatori si leggono dallo stato del thread: servono messaggi con lo stato impostato
        t = v.split('+') if v != 'ctrl++' else ['ctrl', '+']; tid = u.GetWindowThreadProcessId(h, None); me = ctypes.windll.kernel32.GetCurrentThreadId()
        u.AttachThreadInput(me, tid, True); st = (ctypes.c_ubyte * 256)(); u.GetKeyboardState(st); old = bytes(st)
        for m_ in t[:-1]: st[VK[m_]] = 0x80
        u.SetKeyboardState(st); c = VK.get(t[-1]) or ord(t[-1].upper()); sc = u.MapVirtualKeyW(c, 0) << 16; u.PostMessageW(h, 0x100, c, 1 | sc); time.sleep(.12); u.PostMessageW(h, 0x101, c, 0xC0000001 | sc); time.sleep(.05)
        u.SetKeyboardState((ctypes.c_ubyte * 256)(*old)); u.AttachThreadInput(me, tid, False); time.sleep(.25)
    elif k == 'scrivi':
        for c in v: post(0x102, ord(c), 1)
        time.sleep(.3)
    elif k == 'schermo-clic':  # coordinate dello schermo, come le dà elementi.ps1
        q = w.POINT(*map(lambda t: int(float(t)), v.split(','))); u.ScreenToClient(h, ctypes.byref(q)); move(q.x, q.y); post(0x201, 1, lp(q.x, q.y)); post(0x202, 0, lp(q.x, q.y)); time.sleep(.3)
    elif k == 'chiudi': u.PostMessageW(h, 0x10, 0, 0); time.sleep(.3)
    elif k == 'finesessione':  # ciò che manda Windows quando si spegne
        u.SendMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]; print(u.SendMessageW(h, 0x11, 0, 0)); u.SendMessageW(h, 0x16, 1, 0)
    elif k == 'attendi': time.sleep(int(v) / 1000)
    elif k == 'misura':
        x, y = map(int, v.split(',')); u.SetWindowPos(h, 0, 0, 0, x, y, 0x16); time.sleep(.6)
    elif k == 'schermo':
        # dallo schermo vero, per Mica e vetro: la finestra viene davanti per un attimo, senza prendere il fuoco
        from PIL import ImageGrab
        u.SetWindowPos.argtypes = [w.HWND, w.HWND, ctypes.c_int, ctypes.c_int, ctypes.c_int, ctypes.c_int, w.UINT]
        u.SetWindowPos(h, -1, 0, 0, 0, 0, 0x13); time.sleep(.7); r = w.RECT(); u.GetWindowRect(h, ctypes.byref(r))
        ImageGrab.grab((r.left, r.top, r.right, r.bottom), all_screens=True).save(v); u.SetWindowPos(h, -2, 0, 0, 0, 0, 0x13); u.SetWindowPos(h, 1, 0, 0, 0, 0, 0x13); print(v)
