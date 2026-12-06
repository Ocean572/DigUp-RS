//! Measured verification for issue #33 (the reload memory doubling). `#[ignore]`
//! — it builds a 100k-vector index (~150 MB) and takes ~40 s, so CI never runs
//! it; run it on demand to reproduce the PR's peak-RSS numbers:
//!
//! ```sh
//! MEASURE_N=100000 cargo test -p digup-core --test reload_memory -- --nocapture --test-threads=1
//! ```
//!
//! It samples VmRSS during a warm reload and compares the OLD verb shape
//! (`let s2 = Searcher::new(..); drop(s1);` — the new matrix is built while the
//! old searcher is still alive, so two matrices peak together) with the NEW
//! in-place shape (`s1.reload()` — `release_vectors` munmaps the old matrix
//! before the new one is mapped, so RSS never exceeds one matrix).

use digup_core::searcher::Searcher;
use digup_core::IndexStore;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn rss_kb() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("VmRSS:"))
                .and_then(|l| l.split_whitespace().nth(1))
                .and_then(|v| v.parse().ok())
        })
        .unwrap_or(0)
}

struct Sampler {
    stop: Arc<AtomicBool>,
    peak: Arc<AtomicUsize>,
    handle: Option<std::thread::JoinHandle<()>>,
}

impl Sampler {
    fn start() -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let peak = Arc::new(AtomicUsize::new(0));
        let s = stop.clone();
        let p = peak.clone();
        let handle = std::thread::spawn(move || {
            while !s.load(Ordering::Relaxed) {
                let r = rss_kb();
                if r > p.load(Ordering::Relaxed) {
                    p.store(r, Ordering::Relaxed);
                }
                std::thread::sleep(Duration::from_micros(500));
            }
        });
        Self {
            stop,
            peak,
            handle: Some(handle),
        }
    }
    fn stop_and_peak(&mut self) -> usize {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
        self.peak.load(Ordering::Relaxed)
    }
}

#[ignore = "builds a 100k-vector index and samples RSS; run on demand, see the module doc"]
#[test]
fn measure_reload_peak_rss() {
    let n: usize = std::env::var("MEASURE_N")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(100_000);
    let dir = std::env::temp_dir().join("digup-rss-measure");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = IndexStore::open(&dir, digup_core::MAIN_FILE).unwrap();

    // Build the index OUTSIDE the sampling window: n files, one fp16 vector row each.
    let build_start = Instant::now();
    store
        .db
        .transaction(|| {
            for i in 0..n {
                let file = store
                    .insert(&digup_core::Candidate {
                        path: format!("/measure/doc_{i}.txt"),
                        kind: digup_core::FileKind::Doc,
                        size: 10,
                        mtime: 1.0,
                        inode: i as u64,
                        device: 3,
                    })
                    .unwrap();
                store
                    .finish(file, "done", None, Default::default())
                    .unwrap();
                let mut v = vec![0.0f32; digup_core::vectors::DIMENSION];
                v[0] = 1.0;
                store
                    .add_segment(
                        file,
                        digup_core::SegmentKind::Chunk,
                        digup_core::Modality::Text,
                        None,
                        None,
                        Some("x"),
                        Some("x"),
                        Some(&v),
                    )
                    .unwrap();
            }
            Ok(())
        })
        .unwrap();
    eprintln!(
        "MEASURE built {n} vector rows in {:.1}s",
        build_start.elapsed().as_secs_f64()
    );

    let matrix_mib = n as f64 * 768.0 * 2.0 / (1024.0 * 1024.0);
    eprintln!("MEASURE one matrix = {matrix_mib:.1} MiB");

    // Warm searcher = baseline (one matrix resident).
    let warm = Searcher::new(&store, true).unwrap();
    assert_eq!(warm.vector_count(), n);
    std::thread::sleep(Duration::from_millis(200));
    let baseline_kb = rss_kb();
    eprintln!(
        "MEASURE baseline RSS (one matrix resident) = {:.1} MiB",
        baseline_kb as f64 / 1024.0
    );

    // --- Pattern A: the OLD verb shape — construct the new searcher while the
    // old one is still alive, then drop the old. Two matrices peak together. ---
    let mut a = Sampler::start();
    let a_start = Instant::now();
    {
        let s2 = Searcher::new(&store, true).unwrap();
        assert_eq!(s2.vector_count(), n);
        // `warm` (s1) is still alive here — that is the point.
        drop(s2);
    }
    let a_elapsed = a_start.elapsed();
    std::thread::sleep(Duration::from_millis(100));
    let peak_a_mib = a.stop_and_peak() as f64 / 1024.0;
    eprintln!(
        "MEASURE PATTERN-A (construct-then-assign) peak RSS = {peak_a_mib:.1} MiB in {:.2}s  (+{:.1} MiB over baseline)",
        a_elapsed.as_secs_f64(),
        peak_a_mib - baseline_kb as f64 / 1024.0
    );

    // Let the allocator/page cache settle back toward baseline.
    drop(warm);
    std::thread::sleep(Duration::from_millis(300));

    // --- Pattern B: the NEW in-place shape — reload releases the old matrix
    // (munmap) before loading the new one. One matrix peaks. ---
    let mut warm2 = Searcher::new(&store, true).unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let baseline2_kb = rss_kb();
    let mut b = Sampler::start();
    let b_start = Instant::now();
    warm2.reload().unwrap();
    assert_eq!(warm2.vector_count(), n);
    let b_elapsed = b_start.elapsed();
    std::thread::sleep(Duration::from_millis(100));
    let peak_b_mib = b.stop_and_peak() as f64 / 1024.0;
    eprintln!(
        "MEASURE PATTERN-B (in-place reload)   peak RSS = {peak_b_mib:.1} MiB in {:.2}s  (+{:.1} MiB over baseline)",
        b_elapsed.as_secs_f64(),
        peak_b_mib - baseline2_kb as f64 / 1024.0
    );
    eprintln!(
        "MEASURE RESULT n={n} matrix={matrix_mib:.1}MiB  old_peak=+{:.1}MiB  new_peak=+{:.1}MiB  saved={:.1}MiB",
        peak_a_mib - baseline_kb as f64 / 1024.0,
        peak_b_mib - baseline2_kb as f64 / 1024.0,
        (peak_a_mib - baseline_kb as f64 / 1024.0) - (peak_b_mib - baseline2_kb as f64 / 1024.0)
    );

    std::fs::remove_dir_all(&dir).ok();
}
