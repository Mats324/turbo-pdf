//! Prova B: memoria condivisa, messaggi e pool di processi worker.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::windows::io::AsRawHandle;
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::ProcessStatus::*;
use windows::core::HSTRING;

pub const TILE: u32 = 512;
pub const TILE_BYTES: usize = (TILE * TILE * 4) as usize;

pub struct Shm {
    handle: HANDLE,
    ptr: *mut u8,
}
unsafe impl Send for Shm {}

impl Shm {
    pub fn open_or_create(name: &str) -> Result<Self> {
        unsafe {
            let handle = CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, TILE_BYTES as u32, &HSTRING::from(name))?;
            let view = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, TILE_BYTES);
            if view.Value.is_null() {
                bail!("MapViewOfFile fallita");
            }
            Ok(Self { handle, ptr: view.Value.cast() })
        }
    }
    pub fn as_ptr(&self) -> *mut u8 {
        self.ptr
    }
    fn copy(&self, len: usize) -> Vec<u8> {
        assert!(len <= TILE_BYTES);
        unsafe { std::slice::from_raw_parts(self.ptr, len) }.to_vec()
    }
}
impl Drop for Shm {
    fn drop(&mut self) {
        unsafe {
            let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.ptr.cast() });
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Un tassello: pagina, scala in millesimi, colonna e riga.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub page: u32,
    pub scale: u32,
    pub col: u32,
    pub row: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Job {
    pub key: Key,
    pub w: u32,
    pub h: u32,
}

pub fn encode(job: &Job) -> [u8; 24] {
    let mut b = [0; 24];
    for (i, v) in [job.key.page, job.key.scale, job.key.col, job.key.row, job.w, job.h].into_iter().enumerate() {
        b[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
    b
}
pub fn decode(b: &[u8; 24]) -> Job {
    let v = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
    Job { key: Key { page: v(0), scale: v(1), col: v(2), row: v(3) }, w: v(4), h: v(5) }
}

pub struct Tile {
    pub key: Key,
    pub w: u32,
    pub h: u32,
    pub bgra: Vec<u8>,
}

struct Worker {
    child: Child,
    tx: ChildStdin,
    rx: ChildStdout,
    shm: Shm,
}

fn read_u32(r: &mut impl Read) -> Result<u32> {
    let mut b = [0; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}

impl Worker {
    fn start(cfg: &Config, job: HANDLE, n: u32) -> Result<(Self, Vec<(f32, f32)>)> {
        static SEQ: AtomicU32 = AtomicU32::new(0);
        let name = format!("Local\\turbopdf-{}-{n}-{}", std::process::id(), SEQ.fetch_add(1, Relaxed));
        let shm = Shm::open_or_create(&name)?;
        let mut child = Command::new(&cfg.exe)
            .args([&name, cfg.dll.to_str().context("dll")?, cfg.pdf.to_str().context("pdf")?])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("avvio {:?}", cfg.exe))?;
        unsafe { AssignProcessToJobObject(job, HANDLE(child.as_raw_handle()))? };
        let tx = child.stdin.take().unwrap();
        let mut rx = child.stdout.take().unwrap();
        let count = read_u32(&mut rx)?;
        if count > 1_000_000 {
            bail!("numero di pagine non credibile: {count}");
        }
        let mut raw = vec![0u8; count as usize * 8];
        rx.read_exact(&mut raw)?;
        let f = |b: &[u8]| f32::from_le_bytes(b.try_into().unwrap());
        let sizes = raw.chunks_exact(8).map(|c| (f(&c[..4]), f(&c[4..]))).collect();
        Ok((Self { child, tx, rx, shm }, sizes))
    }
    /// Errore esterno: il canale è rotto e il processo va sostituito. `None`: la pagina non si disegna, il processo è sano.
    fn render(&mut self, job: &Job) -> Result<Option<(Vec<u8>, u32)>> {
        self.tx.write_all(&encode(job))?;
        self.tx.flush()?;
        let status = read_u32(&mut self.rx)?;
        let micros = read_u32(&mut self.rx)?;
        if status != 0 {
            return Ok(None);
        }
        Ok(Some((self.shm.copy((job.w * job.h * 4) as usize), micros)))
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Clone)]
pub struct Config {
    pub exe: PathBuf,
    pub dll: PathBuf,
    pub pdf: PathBuf,
    pub workers: u32,
}

#[derive(Default)]
struct Queue {
    jobs: Vec<Job>,
    running: HashMap<Key, u32>,
    pids: HashMap<u32, u32>,
}

struct Shared {
    q: Mutex<Queue>,
    wake: Condvar,
    stop: AtomicBool,
    restarts: AtomicU32,
    done: AtomicU64,
    render_us: AtomicU64,
}

pub struct Pool {
    shared: Arc<Shared>,
    threads: Vec<std::thread::JoinHandle<()>>,
    pub sizes: Vec<(f32, f32)>,
    /// Tempo fino alle dimensioni delle pagine del primo worker.
    pub opened_in: Duration,
}

impl Pool {
    /// `sink` è chiamata dai thread del pool.
    pub fn start(cfg: Config, sink: impl Fn(Result<Tile, Key>) + Send + Sync + 'static) -> Result<Self> {
        let t = Instant::now();
        let job = unsafe {
            let job = CreateJobObjectW(None, None)?;
            let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_PROCESS_MEMORY;
            info.ProcessMemoryLimit = 1 << 30;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const info).cast(), size_of_val(&info) as u32)?;
            job.0 as isize
        };
        let shared = Arc::new(Shared {
            q: Mutex::default(),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
            restarts: AtomicU32::new(0),
            done: AtomicU64::new(0),
            render_us: AtomicU64::new(0),
        });
        let (first, sizes) = Worker::start(&cfg, HANDLE(job as _), 0)?;
        let opened_in = t.elapsed();
        let sink = Arc::new(sink);
        let mut first = Some(first);
        let threads = (0..cfg.workers)
            .map(|n| {
                let (shared, sink, cfg, mut worker) = (shared.clone(), sink.clone(), cfg.clone(), first.take());
                std::thread::spawn(move || {
                    let mut fails: HashMap<Key, u32> = HashMap::new();
                    while !shared.stop.load(Relaxed) {
                        if worker.is_none() {
                            match Worker::start(&cfg, HANDLE(job as _), n) {
                                Ok((w, _)) => worker = Some(w),
                                Err(e) => {
                                    eprintln!("worker {n}: {e:#}");
                                    std::thread::sleep(Duration::from_millis(200));
                                    continue;
                                }
                            }
                        }
                        let w = worker.as_mut().unwrap();
                        let next = {
                            let mut q = shared.q.lock().unwrap();
                            q.pids.insert(n, w.child.id());
                            while q.jobs.is_empty() && !shared.stop.load(Relaxed) {
                                q = shared.wake.wait(q).unwrap();
                            }
                            if shared.stop.load(Relaxed) {
                                break;
                            }
                            let j = q.jobs.remove(0);
                            q.running.insert(j.key, n);
                            j
                        };
                        let out = w.render(&next);
                        shared.q.lock().unwrap().running.remove(&next.key);
                        match out {
                            Ok(Some((bgra, us))) => {
                                shared.done.fetch_add(1, Relaxed);
                                shared.render_us.fetch_add(us as u64, Relaxed);
                                sink(Ok(Tile { key: next.key, w: next.w, h: next.h, bgra }));
                            }
                            broken => {
                                if broken.is_err() {
                                    worker = None;
                                    shared.restarts.fetch_add(1, Relaxed);
                                }
                                let f = fails.entry(next.key).or_default();
                                *f += 1;
                                if *f < 2 {
                                    shared.q.lock().unwrap().jobs.insert(0, next);
                                    shared.wake.notify_one();
                                } else {
                                    sink(Err(next.key));
                                }
                            }
                        }
                    }
                })
            })
            .collect();
        Ok(Self { shared, threads, sizes, opened_in })
    }

    /// Sostituisce la coda: tutto ciò che non serve più sparisce prima di partire.
    pub fn want(&self, jobs: impl Iterator<Item = Job>) {
        let mut q = self.shared.q.lock().unwrap();
        let running = std::mem::take(&mut q.running);
        q.jobs = jobs.filter(|j| !running.contains_key(&j.key)).collect();
        q.running = running;
        drop(q);
        self.shared.wake.notify_all();
    }
    pub fn pids(&self) -> Vec<u32> {
        self.shared.q.lock().unwrap().pids.values().copied().collect()
    }
    pub fn restarts(&self) -> u32 {
        self.shared.restarts.load(Relaxed)
    }
    /// Tasselli fatti e microsecondi medi nel worker.
    pub fn stats(&self) -> (u64, u64) {
        let n = self.shared.done.load(Relaxed);
        (n, self.shared.render_us.load(Relaxed) / n.max(1))
    }
}
impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.stop.store(true, Relaxed);
        self.shared.wake.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

/// Memoria privata di un processo, in byte.
pub fn private_bytes(pid: u32) -> u64 {
    use windows::Win32::System::Threading::*;
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ, false, pid) else { return 0 };
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        let ok = GetProcessMemoryInfo(h, (&raw mut c).cast(), size_of_val(&c) as u32).is_ok();
        let _ = CloseHandle(h);
        if ok { c.PrivateUsage as u64 } else { 0 }
    }
}

pub fn percentile(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_by(f64::total_cmp);
    v[((v.len() - 1) as f64 * p).round() as usize]
}

/// Cicli di CPU spesi dal thread corrente: non contano le attese (vsync, lock).
pub fn thread_cycles() -> u64 {
    use windows::Win32::System::{Threading::GetCurrentThread, WindowsProgramming::QueryThreadCycleTime};
    let mut c = 0;
    unsafe {
        let _ = QueryThreadCycleTime(GetCurrentThread(), &mut c);
    }
    c
}

/// Cicli per millisecondo, misurati tenendo occupato il thread.
pub fn cycles_per_ms() -> f64 {
    let (t, c) = (Instant::now(), thread_cycles());
    while t.elapsed() < Duration::from_millis(60) {
        std::hint::spin_loop();
    }
    (thread_cycles() - c) as f64 / (t.elapsed().as_secs_f64() * 1000.0)
}
