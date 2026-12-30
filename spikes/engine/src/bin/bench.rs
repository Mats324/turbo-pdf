//! Prova B: velocità del pool senza interfaccia.
//! Uso: bench <pdfium.dll> <pdf> <worker,worker,...>
use std::sync::mpsc;
use std::time::{Duration, Instant};

use anyhow::Result;
use turbopdf_spike_ipc::*;

fn jobs(sizes: &[(f32, f32)], pages: impl Iterator<Item = u32>, scale: u32) -> Vec<Job> {
    let mut v = Vec::new();
    for page in pages {
        let s = sizes[page as usize];
        let k = scale as f32 / 1000.0;
        let (w, h) = ((s.0 * k).round() as u32, (s.1 * k).round() as u32);
        for row in 0..h.div_ceil(TILE) {
            for col in 0..w.div_ceil(TILE) {
                v.push(Job { key: Key { page, scale, col, row }, w: (w - col * TILE).min(TILE), h: (h - row * TILE).min(TILE) });
            }
        }
    }
    v
}

fn kill(pid: u32) {
    use windows::Win32::System::Threading::*;
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, false, pid).expect("processo");
        TerminateProcess(h, 9).expect("terminazione");
    }
}

fn main() -> Result<()> {
    let a: Vec<String> = std::env::args().collect();
    let exe = std::env::current_exe()?.with_file_name("worker.exe");
    for n in a[3].split(',') {
        let cfg = Config { exe: exe.clone(), dll: a[1].clone().into(), pdf: a[2].clone().into(), workers: n.parse()? };
        let (tx, rx) = mpsc::channel();
        let t0 = Instant::now();
        let pool = Pool::start(cfg, move |t| { let _ = tx.send((Instant::now(), t.map(|t| t.bgra.len()))); })?;
        pool.want(jobs(&pool.sizes, 0..1, 2000).into_iter().take(1));
        let first = rx.recv()?.0 - t0;
        // si lascia partire ogni worker prima di misurare
        std::thread::sleep(Duration::from_millis(1500));
        let total = pool.sizes.len() as u32;
        let list = jobs(&pool.sizes, (0..60).map(|i| i * total / 60), 2000);
        let count = list.len();
        let t = Instant::now();
        pool.want(list.into_iter());
        let mut bad = 0;
        for _ in 0..count {
            bad += rx.recv_timeout(Duration::from_secs(30))?.1.is_err() as u32;
        }
        let secs = t.elapsed().as_secs_f64();
        let mem: u64 = pool.pids().iter().map(|p| private_bytes(*p)).sum();
        println!("worker={n} pagine={total} dimensioni={:?} primo_tassello={first:?} tasselli={count} falliti={bad} al_secondo={:.0} media_worker={}us memoria_worker={}MB",
            pool.opened_in, count as f64 / secs, pool.stats().1, mem >> 20);
        if n == "4" {
            // un worker muore a metà lavoro
            let list = jobs(&pool.sizes, 100..220, 2000);
            let count = list.len();
            pool.want(list.into_iter());
            let mut ok = 0;
            for i in 0..count {
                // si uccide a lavoro certamente in corso
                if i == 50 || i == 400 {
                    kill(pool.pids()[i / 300]);
                }
                ok += rx.recv_timeout(Duration::from_secs(30))?.1.is_ok() as usize;
            }
            println!("  worker ucciso: tasselli riusciti {ok}/{count}, riavvii {}", pool.restarts());
        }
    }
    Ok(())
}
