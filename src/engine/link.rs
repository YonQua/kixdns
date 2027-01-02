// Process-wide link policy for the isolated KixDNS candidate.
use std::{
    future::{Future, poll_fn},
    sync::{
        OnceLock, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    task::Poll,
    time::{Duration, Instant},
};
use tokio::sync::watch;

struct Monitor {
    domestic: Vec<String>,
    epoch: AtomicU64,
    barrier: RwLock<()>,
    notify: watch::Sender<()>,
}

fn monitor() -> Option<&'static Monitor> {
    static LINK: OnceLock<Option<Monitor>> = OnceLock::new();
    LINK.get_or_init(|| {
        let path = std::env::var_os("KIXDNS_LINK_FILE")?;
        let domestic = std::env::var("KIXDNS_LOCAL_UPSTREAMS")
            .unwrap_or_default()
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from)
            .collect();
        let monitor = Monitor {
            domestic,
            epoch: AtomicU64::new(0),
            barrier: RwLock::new(()),
            notify: watch::channel(()).0,
        };
        std::thread::spawn(move || {
            let m = self::monitor().unwrap();
            let mut last = None;
            let mut heartbeat = Instant::now();
            loop {
                let valid = std::fs::symlink_metadata(&path)
                    .ok()
                    .filter(|meta| meta.is_file())
                    .and_then(|_| std::fs::File::open(&path).ok())
                    .and_then(|mut f| {
                        use std::io::Read;
                        let meta = f.metadata().ok()?;
                        if !meta.is_file() || meta.len() > 32 {
                            return None;
                        }
                        let mut s = String::new();
                        f.read_to_string(&mut s).ok()?;
                        let modified = meta.modified().ok()?;
                        if s.trim() != "online" {
                            return None;
                        }
                        if last != Some(modified) {
                            heartbeat = Instant::now().checked_sub(modified.elapsed().ok()?)?;
                            last = Some(modified);
                        }
                        Some(heartbeat.elapsed() < Duration::from_secs(15))
                    })
                    .unwrap_or(false);
                if valid != (m.epoch.load(Ordering::Acquire) % 2 == 1) {
                    let epoch = {
                        let _guard = m.barrier.write().unwrap();
                        m.epoch.fetch_add(1, Ordering::AcqRel) + 1
                    };
                    m.notify.send_replace(());
                    tracing::info!(epoch, online = valid, "DNS link transition");
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        });
        Some(monitor)
    })
    .as_ref()
}

tokio::task_local! {pub(crate) static REFRESH_EPOCH: u64;}
pub fn current() -> u64 {
    monitor().map_or(1, |m| m.epoch.load(Ordering::Acquire))
}
pub fn offline() -> bool {
    current().is_multiple_of(2)
}
pub fn domestic(rule: &str, upstream: &str) -> bool {
    matches!(rule, "cn" | "baidu" | "direct" | "ddns")
        && monitor().is_some_and(|m| {
            upstream
                .split(',')
                .all(|u| m.domestic.iter().any(|s| s == u.trim()))
        })
}

// A transition waits for synchronous poll sections, never for network I/O.
// Spawned transport futures need their own barrier because abort is asynchronous.
pub fn guard<F: Future>(epoch: u64, future: F) -> impl Future<Output = Option<F::Output>> {
    async move {
        let Some(m) = monitor() else {
            return Some(future.await);
        };
        let mut rx = m.notify.subscribe();
        tokio::pin!(future);
        let guarded = poll_fn(|cx| {
            let _permit = m.barrier.read().unwrap();
            if current() != epoch {
                return Poll::Ready(None);
            }
            future.as_mut().poll(cx).map(Some)
        });
        tokio::pin!(guarded);
        loop {
            tokio::select! {
                biased;
                _ = rx.changed() => if current() != epoch { return None; },
                done = &mut guarded => return done,
            }
        }
    }
}
