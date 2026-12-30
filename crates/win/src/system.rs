//! Preferenze di Windows che l'interfaccia rispetta.
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Tema a contrasto elevato attivo in Windows.
pub fn high_contrast() -> bool {
    unsafe {
        let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some((&raw mut hc).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
    }
}
/// «Effetti di animazione» spenti in Windows.
pub fn wants_stillness() -> bool {
    let mut on = windows::core::BOOL(1);
    unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() && !on.as_bool() }
}

/// Trasparenze ammesse: no se spente in Windows, con contrasto elevato, desktop remoto o risparmio batteria.
pub fn allows_transparency() -> bool {
    unsafe {
        let (mut v, mut n) = (1u32, 4u32);
        let r = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n));
        let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
        let _ = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some((&raw mut hc).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
        let mut p = SYSTEM_POWER_STATUS::default();
        let _ = GetSystemPowerStatus(&mut p);
        !(r == ERROR_SUCCESS && v == 0) && !hc.dwFlags.contains(HCF_HIGHCONTRASTON) && GetSystemMetrics(SM_REMOTESESSION) == 0 && p.SystemStatusFlag != 1
    }
}

/// Chiede a Windows di riavviare il programma se lo chiude per un aggiornamento o se si blocca dopo il primo minuto.
pub fn restart_after_update() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn RegisterApplicationRestart(command: *const u16, flags: u32) -> i32;
    }
    unsafe { RegisterApplicationRestart(std::ptr::null(), 0) };
}

type Farewell = Box<dyn Fn()>;
/// Chiama `f` quando Windows chiude la sessione dell'utente. `f` ha pochi secondi. Vale finché la finestra esiste.
pub fn on_session_end(hwnd: isize, f: impl Fn() + 'static) {
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
    const ID: usize = 0x7475;
    unsafe extern "system" fn hook(h: HWND, m: u32, w: WPARAM, l: LPARAM, _: usize, data: usize) -> LRESULT {
        unsafe {
            if m == WM_ENDSESSION && w.0 != 0 {
                let f = &*(data as *const Farewell);
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f));
            }
            if m == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(h, Some(hook), ID);
                drop(Box::from_raw(data as *mut Farewell));
            }
            DefSubclassProc(h, m, w, l)
        }
    }
    let data = Box::into_raw(Box::new(Box::new(f) as Farewell));
    unsafe { if !SetWindowSubclass(HWND(hwnd as *mut _), Some(hook), ID, data as usize).as_bool() { drop(Box::from_raw(data)) } }
}

fn window(h: isize) -> windows::Win32::Foundation::HWND {
    windows::Win32::Foundation::HWND(h as *mut _)
}
/// Punto della finestra, in pixel veri, sullo schermo.
pub fn to_screen(hwnd: isize, x: i32, y: i32) -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT { x, y };
    unsafe { let _ = windows::Win32::Graphics::Gdi::ClientToScreen(window(hwnd), &mut p); }
    (p.x, p.y)
}
pub fn to_client(hwnd: isize, x: i32, y: i32) -> (i32, i32) {
    let mut p = windows::Win32::Foundation::POINT { x, y };
    unsafe { let _ = windows::Win32::Graphics::Gdi::ScreenToClient(window(hwnd), &mut p); }
    (p.x, p.y)
}
/// La finestra che si vede in quel punto, di qualunque programma.
pub fn window_at(x: i32, y: i32) -> isize {
    unsafe { GetAncestor(WindowFromPoint(windows::Win32::Foundation::POINT { x, y }), GA_ROOT).0 as isize }
}
/// Quanto il riquadro della finestra sporge, invisibile, oltre il bordo che si vede: sinistra, alto, destra, basso.
fn overhang(h: windows::Win32::Foundation::HWND) -> [i32; 4] {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    let (mut all, mut seen) = (RECT::default(), RECT::default());
    unsafe {
        if GetWindowRect(h, &mut all).is_err() || DwmGetWindowAttribute(h, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), size_of::<RECT>() as u32).is_err() { return [0; 4] }
    }
    [seen.left - all.left, seen.top - all.top, all.right - seen.right, all.bottom - seen.bottom].map(|v| v.clamp(0, 40))
}
/// Sposta una finestra, con l'angolo visibile in quel punto. Manda messaggi alla finestra: mai mentre la si sta disegnando.
pub fn move_to(hwnd: isize, x: i32, y: i32) {
    let h = window(hwnd);
    unsafe {
        if IsZoomed(h).as_bool() || IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        let o = overhang(h);
        let _ = SetWindowPos(h, None, x - o[0], y - o[1], 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}
/// Riquadri uguali che riempiono un'area: affiancati fino a tre, poi su più righe. L'ultima riga si allarga.
pub fn grid(n: usize, area: [i32; 4]) -> Vec<[i32; 4]> {
    if n == 0 { return Vec::new() }
    let [l, t, r, b] = area;
    let cols = if n <= 3 { n } else { (n as f64).sqrt().ceil() as usize };
    // uno schermo in piedi si divide per il lungo
    let cols = if r - l < b - t { n.div_ceil(cols) } else { cols };
    let rows = n.div_ceil(cols);
    (0..n).map(|i| {
        let (row, col) = (i / cols, i % cols);
        let here = if row + 1 == rows { n - row * cols } else { cols };
        let x = |c: usize| l + ((r - l) as i64 * c as i64 / here as i64) as i32;
        let y = |k: usize| t + ((b - t) as i64 * k as i64 / rows as i64) as i32;
        [x(col), y(row), x(col + 1), y(row + 1)]
    }).collect()
}
/// Uno schermo collegato.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Monitor {
    pub area: [i32; 4],
    /// Senza la barra delle applicazioni.
    pub work: [i32; 4],
    pub main: bool,
}
/// Gli schermi, da sinistra a destra.
pub fn monitors() -> Vec<Monitor> {
    use windows::Win32::Foundation::{LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
    unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> windows::core::BOOL {
        unsafe {
            let out = &mut *(out.0 as *mut Vec<Monitor>);
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let r = |r: RECT| [r.left, r.top, r.right, r.bottom];
            if GetMonitorInfoW(m, &mut i).as_bool() { out.push(Monitor { area: r(i.rcMonitor), work: r(i.rcWork), main: i.dwFlags & 1 != 0 }) }
        }
        true.into()
    }
    let mut v: Vec<Monitor> = Vec::new();
    unsafe { let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&raw mut v as isize)); }
    v.sort_by_key(|m| (m.area[0], m.area[1]));
    v
}
fn overlap(a: [i32; 4], b: [i32; 4]) -> i64 {
    (a[2].min(b[2]) - a[0].max(b[0])).max(0) as i64 * (a[3].min(b[3]) - a[1].max(b[1])).max(0) as i64
}
/// Lo schermo che contiene la parte più grande della finestra.
pub fn monitor_of(hwnd: isize) -> usize {
    let Some(r) = place(hwnd) else { return 0 };
    monitors().iter().enumerate().max_by_key(|(i, m)| (overlap(m.area, r), std::cmp::Reverse(*i))).map_or(0, |m| m.0)
}
/// Riquadro della finestra. Niente se è ridotta a icona o ingrandita: lì il posto lo decide Windows.
pub fn place(hwnd: isize) -> Option<[i32; 4]> {
    let mut r = windows::Win32::Foundation::RECT::default();
    unsafe {
        if IsIconic(window(hwnd)).as_bool() || IsZoomed(window(hwnd)).as_bool() { return None }
        GetWindowRect(window(hwnd), &mut r).ok()?;
    }
    Some([r.left, r.top, r.right, r.bottom])
}
pub fn set_place(hwnd: isize, [l, t, r, b]: [i32; 4]) {
    unsafe { let _ = SetWindowPos(window(hwnd), None, l, t, r - l, b - t, SWP_NOZORDER | SWP_NOACTIVATE); }
}
/// Riquadro della stessa grandezza, o più piccolo se non ci sta, tutto dentro l'area.
pub fn fit([l, t, r, b]: [i32; 4], area: [i32; 4]) -> [i32; 4] {
    let (w, h) = ((r - l).min(area[2] - area[0]), (b - t).min(area[3] - area[1]));
    let (x, y) = (l.clamp(area[0], area[2] - w), t.clamp(area[1], area[3] - h));
    [x, y, x + w, y + h]
}
/// Riporta in vista una finestra rimasta su uno schermo che non c'è più. Se la barra del titolo si raggiunge, non la tocca.
pub fn rescue(hwnd: isize) {
    let (Some(r), list) = (place(hwnd), monitors()) else { return };
    let title = [r[0], r[1], r[2], r[1] + 40];
    if list.iter().any(|m| overlap(m.work, title) > 120 * 20) { return }
    if let Some(m) = list.iter().find(|m| m.main).or(list.first()) { set_place(hwnd, fit(r, m.work)) }
}
/// Porta la finestra su un altro schermo, nello stesso punto in proporzione. Ingrandita resta ingrandita.
pub fn to_monitor(hwnd: isize, i: usize) {
    let list = monitors();
    let Some(to) = list.get(i) else { return };
    let h = window(hwnd);
    unsafe {
        let big = IsZoomed(h).as_bool();
        if big || IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
        if let (Some(r), Some(from)) = (place(hwnd), list.get(monitor_of(hwnd))) {
            let (a, b) = (from.work, to.work);
            let k = |v: i32, a0: i32, a1: i32, b0: i32, b1: i32| b0 + ((v - a0) as i64 * (b1 - b0) as i64 / (a1 - a0).max(1) as i64) as i32;
            let (x, y) = (k(r[0], a[0], a[2], b[0], b[2]), k(r[1], a[1], a[3], b[1], b[3]));
            set_place(hwnd, fit([x, y, x + r[2] - r[0], y + r[3] - r[1]], b));
        }
        if big { let _ = ShowWindow(h, SW_MAXIMIZE); }
    }
}
pub fn on_top(hwnd: isize, on: bool) {
    unsafe { let _ = SetWindowPos(window(hwnd), Some(if on { HWND_TOPMOST } else { HWND_NOTOPMOST }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spread {
    Grid,
    Columns,
    Rows,
    /// Una sull'altra, sfalsate: si vedono tutti i titoli.
    Cascade,
}
pub fn arrange(n: usize, how: Spread, area: [i32; 4]) -> Vec<[i32; 4]> {
    let [l, t, r, b] = area;
    match how {
        Spread::Grid => grid(n, area),
        Spread::Columns => (0..n as i32).map(|i| { let x = |i: i32| l + (r - l) * i / n as i32; [x(i), t, x(i + 1), b] }).collect(),
        Spread::Rows => (0..n as i32).map(|i| { let y = |i: i32| t + (b - t) * i / n as i32; [l, y(i), r, y(i + 1)] }).collect(),
        Spread::Cascade => {
            let (w, h) = ((r - l) * 7 / 10, (b - t) * 7 / 10);
            let step = 44.min((r - l - w).min(b - t - h) / (n as i32 - 1).max(1)).max(1);
            (0..n as i32).map(|i| [l + i * step, t + i * step, l + i * step + w, t + i * step + h]).collect()
        }
    }
}
/// Dispone le finestre sullo schermo della prima. Come [`move_to`], mai durante un disegno.
pub fn spread(list: &[isize], how: Spread) {
    let Some(first) = list.first() else { return };
    let Some(m) = monitors().get(monitor_of(*first)).copied() else { return };
    // a cascata quella in uso va per ultima, davanti a tutte
    let mut list = list.to_vec();
    if how == Spread::Cascade { list.reverse() }
    for (h, [l, t, r, b]) in list.iter().map(|h| window(*h)).zip(arrange(list.len(), how, m.work)) {
        unsafe {
            if IsZoomed(h).as_bool() || IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); }
            let o = overhang(h);
            let _ = SetWindowPos(h, Some(HWND_TOP), l - o[0], t - o[1], r - l + o[0] + o[2], b - t + o[1] + o[3], SWP_NOACTIVATE);
        }
    }
}

/// Avviso di sistema, per quando l'interfaccia non può partire.
pub fn message(title: &str, text: &str) {
    use windows::core::HSTRING;
    unsafe {
        MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(title), MB_OK | MB_ICONERROR);
    }
}

/// Segna un file come arrivato da fuori: Windows e Office lo trattano con prudenza. Su dischi senza questa funzione non fa nulla.
pub fn from_outside(p: &std::path::Path) {
    let mut name = p.as_os_str().to_owned();
    name.push(":Zone.Identifier");
    let _ = std::fs::write(name, "[ZoneTransfer]\r\nZoneId=3\r\n");
}

#[cfg(test)]
mod tests {
    use super::{Spread, arrange, fit, grid};
    #[test]
    fn cascade_and_rescue_stay_on_the_screen() {
        let a = [100, 0, 1380, 720];
        for n in 1..40 {
            let v = arrange(n, Spread::Cascade, a);
            assert!(v.len() == n && v.iter().all(|r| fit(*r, a) == *r) && v.windows(2).all(|w| w[0][1] < w[1][1]), "{n}");
        }
        assert_eq!(fit([5000, -900, 5800, -300], a), [580, 0, 1380, 600]);
        assert_eq!(fit([0, 0, 9000, 9000], a), a);
        assert_eq!(arrange(3, Spread::Rows, [0, 0, 10, 9]), [[0, 0, 10, 3], [0, 3, 10, 6], [0, 6, 10, 9]]);
    }
    #[test]
    fn windows_fill_the_screen_without_overlapping() {
        for n in 1..=9 {
            for area in [[0, 0, 1920, 1040], [-1080, 40, 0, 1960]] {
                let g = grid(n, area);
                let size = |r: &[i32; 4]| (r[2] - r[0]) as i64 * (r[3] - r[1]) as i64;
                assert_eq!((g.len(), g.iter().map(size).sum::<i64>()), (n, size(&area)), "{n}");
                for (i, a) in g.iter().enumerate() { for b in &g[i + 1..] { assert!(a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1], "{n}") } }
            }
        }
        assert_eq!(grid(2, [0, 0, 100, 50]), [[0, 0, 50, 50], [50, 0, 100, 50]]);
        assert_eq!(grid(2, [0, 0, 50, 100]), [[0, 0, 50, 50], [0, 50, 50, 100]]);
    }
}
