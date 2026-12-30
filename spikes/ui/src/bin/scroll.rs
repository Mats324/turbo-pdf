//! Prova B: scorrimento di un PDF grande a tasselli, con i worker PDFium.
//! Uso: scroll <worker.exe> <pdfium.dll> <pdf> <numero worker>
//! GPUI_FRAME_LOG=<file> registra il costo di ogni fotogramma sul thread UI.
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

use futures::StreamExt;
use futures::channel::mpsc;
use gpui_kit::*;
use turbopdf_spike_ipc::{Config, Job, Key, Pool, TILE, Tile, cycles_per_ms, percentile, private_bytes, thread_cycles};

const GAP: f32 = 16.0;
const BUDGET: usize = 192 << 20;
const LOW: u32 = 400;
/// Miniature di tutto il documento, preparate a riposo e mai scartate: coprono i salti lunghi.
const MINI: u32 = 150;
/// nome, secondi, px logici al secondo
const PHASES: [(&str, f64, f64); 4] = [("lettura", 6.0, 1500.0), ("veloce", 6.0, 12000.0), ("lancio", 5.0, 120000.0), ("fermo", 2.0, 0.0)];

#[derive(Default)]
struct Stat {
    render: Vec<f64>,
    cpu: Vec<f64>,
    gaps: Vec<f64>,
    frames: usize,
    blank: usize,
    soft: usize,
    from_ms: f64,
}

struct Viewer {
    pool: Pool,
    tiles: HashMap<Key, (Arc<RenderImage>, usize, u64, bool)>,
    bytes: usize,
    tops: Vec<f32>,
    y: f64,
    frame: u64,
    start: Option<Instant>,
    last: Option<Instant>,
    stats: Vec<Stat>,
    settle: Option<f64>,
    done: bool,
    next_mini: usize,
    minis_ms: Option<f64>,
    max_uploads: usize,
    cycles: u64,
    per_ms: f64,
    empty: bool,
}

fn to_image(t: Tile) -> (Key, Arc<RenderImage>, usize) {
    let len = t.bgra.len();
    let img = image::RgbaImage::from_raw(t.w, t.h, t.bgra).expect("dimensione del tassello");
    (t.key, Arc::new(RenderImage::new(vec![image::Frame::new(img)])), len)
}

impl Viewer {
    fn insert(&mut self, (key, img, len): (Key, Arc<RenderImage>, usize)) {
        self.bytes += len;
        if let Some(old) = self.tiles.insert(key, (img, len, self.frame, false)) {
            self.bytes -= old.1;
        }
    }
    fn evict(&mut self, window: &mut Window, cx: &mut App) {
        if self.bytes <= BUDGET {
            return;
        }
        let mut old: Vec<_> = self.tiles.iter().map(|(k, v)| (v.2, *k)).collect();
        old.sort_unstable_by_key(|o| o.0);
        for (used, key) in old {
            if self.bytes <= BUDGET * 9 / 10 || used == self.frame {
                break;
            }
            if key.scale == MINI {
                continue;
            }
            let (img, len, _, _) = self.tiles.remove(&key).unwrap();
            self.bytes -= len;
            cx.drop_image(img, Some(window));
        }
    }
    fn report(&mut self) {
        let mem_app = private_bytes(std::process::id()) >> 20;
        let mem_workers: u64 = self.pool.pids().iter().map(|p| private_bytes(*p)).sum::<u64>() >> 20;
        println!("pagine={} dimensioni_lette_in={:?} tasselli={:?} cache={}MB app={mem_app}MB worker={mem_workers}MB nitido_dopo_stop={:?}ms miniature_pronte_a={:?}ms",
            self.pool.sizes.len(), self.pool.opened_in, self.pool.stats(), self.bytes >> 20, self.settle.map(|s| s.round()), self.minis_ms.map(|s| s.round()));
        for (s, p) in self.stats.iter_mut().zip(PHASES) {
            println!("fase={} da_ms={:.0} fotogrammi={} intervallo_ms p50={:.2} p99={:.2} max={:.2} | con pagina bianca={} con parti sfocate={} | CPU_thread_UI_ms p50={:.2} p99={:.2} max={:.2} sopra_8={} | render() p99={:.2}ms",
                p.0, s.from_ms, s.frames, percentile(&mut s.gaps, 0.5), percentile(&mut s.gaps, 0.99), percentile(&mut s.gaps, 1.0), s.blank, s.soft,
                percentile(&mut s.cpu, 0.5), percentile(&mut s.cpu, 0.99), percentile(&mut s.cpu, 1.0), s.cpu.iter().filter(|c| **c > 8.0).count(), percentile(&mut s.render, 0.99));
        }
    }
}

impl Render for Viewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let now = Instant::now();
        self.frame += 1;
        let start = *self.start.get_or_insert(now);
        let t = (now - start).as_secs_f64();
        let mut acc = 0.0;
        let phase = PHASES.iter().position(|p| {
            acc += p.1;
            t < acc
        });
        let Some(phase) = phase else {
            if !self.done {
                self.done = true;
                self.report();
                cx.quit();
            }
            return div().size_full();
        };
        let dt = self.last.map_or(0.0, |l| (now - l).as_secs_f64());
        self.last = Some(now);
        let speed = PHASES[phase].2;
        let view = window.viewport_size();
        let (vw, vh) = (f32::from(view.width), f32::from(view.height));
        let end = *self.tops.last().unwrap() as f64;
        self.y = (self.y + speed * dt) % (end - vh as f64);

        let sf = window.scale_factor();
        let zoom = 1.3f32;
        let sharp = (zoom * sf * 1000.0).round() as u32;
        let y = self.y as f32;
        let first = self.tops.partition_point(|top| *top <= y).saturating_sub(1);
        let mut paint: Vec<(Arc<RenderImage>, Bounds<Pixels>)> = Vec::new();
        let mut pages: Vec<Bounds<Pixels>> = Vec::new();
        let (mut want, mut later) = (Vec::new(), Vec::new());
        let (mut blank, mut soft) = (false, false);
        let (mut uploads, max_uploads) = (0usize, self.max_uploads);
        let count = self.pool.sizes.len();
        for page in first..count {
            let top = self.tops[page] - y;
            if top > vh * 2.0 {
                break;
            }
            let visible = top < vh;
            let (w, h) = self.pool.sizes[page];
            let left = (vw - w * zoom) / 2.0;
            let mut add = |scale: u32, only_visible: bool, tiles: &mut HashMap<Key, (Arc<RenderImage>, usize, u64, bool)>, frame: u64| -> bool {
                let k = scale as f32 / 1000.0;
                let (pw, ph) = ((w * k).round() as u32, (h * k).round() as u32);
                let to_logical = zoom / k;
                let mut complete = true;
                for row in 0..ph.div_ceil(TILE) {
                    let ty = top + (row * TILE) as f32 * to_logical;
                    let th = (ph - row * TILE).min(TILE);
                    let shown = ty < vh && ty + th as f32 * to_logical > 0.0;
                    if ty + th as f32 * to_logical < 0.0 || (only_visible && !shown) {
                        continue;
                    }
                    for col in 0..pw.div_ceil(TILE) {
                        let key = Key { page: page as u32, scale, col, row };
                        let tw = (pw - col * TILE).min(TILE);
                        if let Some(tile) = tiles.get_mut(&key) {
                            tile.2 = frame;
                            // il primo disegno carica la texture: se il tetto è raggiunto, tocca al prossimo fotogramma
                            if shown && !tile.3 {
                                if tile.1 > 100_000 && uploads >= max_uploads {
                                    complete = false;
                                    continue;
                                }
                                uploads += (tile.1 > 100_000) as usize;
                                tile.3 = true;
                            }
                            if shown {
                                paint.push((tile.0.clone(), Bounds::new(
                                    point(px(left + (col * TILE) as f32 * to_logical), px(ty)),
                                    size(px(tw as f32 * to_logical), px(th as f32 * to_logical)))));
                            }
                        } else {
                            complete &= !shown;
                            let job = Job { key, w: tw, h: th };
                            if shown { want.push(job) } else { later.push(job) }
                        }
                    }
                }
                complete
            };
            // prima la versione leggera, sopra quella nitida
            let mini_ok = add(MINI, false, &mut self.tiles, self.frame);
            let low_ok = add(LOW, false, &mut self.tiles, self.frame);
            let sharp_ok = speed < 20000.0 && add(sharp, false, &mut self.tiles, self.frame);
            if visible {
                pages.push(Bounds::new(point(px(left), px(top)), size(px(w * zoom), px(h * zoom))));
                blank |= !mini_ok && !low_ok && !sharp_ok;
                soft |= !sharp_ok;
            }
        }
        want.append(&mut later);
        // con la coda quasi vuota si preparano le miniature mancanti
        while want.len() < 24 && self.next_mini < count {
            let page = self.next_mini as u32;
            let (w, h) = self.pool.sizes[self.next_mini];
            let key = Key { page, scale: MINI, col: 0, row: 0 };
            let (w, h) = ((w * 0.15).round() as u32, (h * 0.15).round() as u32);
            if self.tiles.contains_key(&key) || w > TILE || h > TILE {
                self.next_mini += 1;
                if self.next_mini == count {
                    self.minis_ms = Some(t * 1000.0);
                }
                continue;
            }
            for p in page..(page + 24).min(count as u32) {
                let (w, h) = self.pool.sizes[p as usize];
                let key = Key { page: p, scale: MINI, col: 0, row: 0 };
                if !self.tiles.contains_key(&key) {
                    want.push(Job { key, w: ((w * 0.15).round() as u32).min(TILE), h: ((h * 0.15).round() as u32).min(TILE) });
                }
            }
            break;
        }
        self.pool.want(want.into_iter());
        self.evict(window, cx);

        let cycles = thread_cycles();
        let cpu = (cycles - std::mem::replace(&mut self.cycles, cycles)) as f64 / self.per_ms;
        if self.empty {
            paint.clear();
        }
        let s = &mut self.stats[phase];
        if s.frames == 0 {
            s.from_ms = t * 1000.0;
        } else {
            s.gaps.push(dt * 1000.0);
            s.cpu.push(cpu);
        }
        s.frames += 1;
        s.blank += blank as usize;
        s.soft += soft as usize;
        if speed == 0.0 && !soft && self.settle.is_none() {
            self.settle = Some(t * 1000.0 - s.from_ms);
        }
        s.render.push(now.elapsed().as_secs_f64() * 1000.0);
        window.request_animation_frame();

        div().size_full().bg(rgb(0x3a3a3d)).child(
            canvas(|_, _, _| (), move |_, _, window, _| {
                for b in pages {
                    window.paint_quad(fill(b, white()));
                }
                for (img, b) in paint {
                    let _ = window.paint_image(b, b, Corners::default(), img, 0, false);
                }
            })
            .size_full(),
        )
    }
}

/// Quanti punti su nove della finestra sono davvero visibili, se è ridotta a icona, se è in primo piano.
fn visibility(h: isize) -> (u32, bool, bool) {
    use windows::Win32::Foundation::*;
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe {
        let h = HWND(h as _);
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let mut seen = 0;
        for i in 1..=3 {
            for j in 1..=3 {
                let p = POINT { x: r.left + (r.right - r.left) * i / 4, y: r.top + (r.bottom - r.top) * j / 4 };
                seen += (GetAncestor(WindowFromPoint(p), GA_ROOT) == h) as u32;
            }
        }
        (seen, IsIconic(h).as_bool(), GetForegroundWindow() == h)
    }
}

fn hwnd(window: &Window) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

fn main() {
    env_logger::init();
    let a: Vec<String> = std::env::args().collect();
    let cfg = Config { exe: a[1].clone().into(), dll: a[2].clone().into(), pdf: a[3].clone().into(), workers: a[4].parse().unwrap() };
    gpui_kit::application().run(move |cx| {
        gpui_kit::init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(point(px(60.), px(40.)), size(px(1300.), px(850.))))),
            // GPUI limita da solo le finestre non attive: falserebbe la misura
            inactive_frame_interval: None,
            low_power_frame_interval: None,
            thermal_frame_interval: None,
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("turboPDF prova B");
            let (tx, mut rx) = mpsc::unbounded();
            let pool = Pool::start(cfg, move |t| {
                if let Ok(t) = t {
                    let _ = tx.unbounded_send(to_image(t));
                }
            })
            .expect("pool");
            let mut top = GAP;
            let mut tops: Vec<f32> = pool.sizes.iter().map(|s| { let t = top; top += s.1 * 1.3 + GAP; t }).collect();
            tops.push(top);
            let handle = hwnd(window);
            cx.new(|cx| {
                // sorvegliante: se per mezzo secondo non arriva un fotogramma, dice perché e prova a svegliare la finestra
                cx.spawn(async move |this: WeakEntity<Viewer>, cx| {
                    loop {
                        cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                        let go = this.update(cx, |v, cx| {
                            if let Some(l) = v.last && !v.done && l.elapsed().as_millis() > 500 {
                                let (seen, icon, front) = visibility(handle);
                                println!("FERMA da {} ms al fotogramma {}: punti visibili {seen}/9, a icona {icon}, in primo piano {front}", l.elapsed().as_millis(), v.frame);
                                cx.notify();
                            }
                            !v.done
                        });
                        if !go.unwrap_or(false) {
                            break;
                        }
                    }
                })
                .detach();
                cx.spawn(async move |this: WeakEntity<Viewer>, cx| {
                    let total: f64 = PHASES.iter().map(|p| p.1).sum();
                    cx.background_executor().timer(std::time::Duration::from_secs_f64(total + 4.0)).await;
                    let _ = this.update(cx, |v, cx| {
                        if !v.done {
                            println!("ATTENZIONE: finestra non più disegnata, misura parziale");
                            v.done = true;
                            v.report();
                            cx.quit();
                        }
                    });
                })
                .detach();
                cx.spawn(async move |this, cx| {
                    while let Some(t) = rx.next().await {
                        if this.update(cx, |v: &mut Viewer, _| v.insert(t)).is_err() {
                            break;
                        }
                    }
                })
                .detach();
                Viewer {
                    pool, tiles: HashMap::new(), bytes: 0, tops, y: 0.0, frame: 0, start: None, last: None,
                    stats: PHASES.iter().map(|_| Stat::default()).collect(), settle: None, done: false, next_mini: 0, minis_ms: None,
                    cycles: 0, per_ms: cycles_per_ms(), empty: std::env::var_os("TURBOPDF_EMPTY").is_some(),
                    max_uploads: std::env::var("TURBOPDF_UPLOADS").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX),
                }
            })
        })
        .detach_and_log_err(cx);
    });
}
