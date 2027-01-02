use std::{
    future::{Future, poll_fn},
    sync::{
        Arc, RwLock,
        atomic::{AtomicU64, Ordering},
    },
    task::Poll,
    time::{Duration, Instant},
};
use tokio::sync::watch;

struct Monitor {
    domestic: Vec<String>,
    rules: Vec<String>,
    epoch: AtomicU64,
    barrier: RwLock<()>,
    notify: watch::Sender<()>,
}

const LEASE: Duration = Duration::from_secs(15);
const INTERVAL: Duration = Duration::from_millis(250);

fn list(key: &str, default: &str) -> Vec<String> {
    std::env::var(key)
        .unwrap_or_else(|_| default.to_owned())
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn sample(path: &std::path::Path) -> Option<(std::time::SystemTime, Instant)> {
    use std::io::Read;
    if !std::fs::symlink_metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 32 {
        return None;
    }
    let mut text = String::new();
    file.take(33).read_to_string(&mut text).ok()?;
    if text.len() > 32 || text.trim() != "online" {
        return None;
    }
    let stamp = meta.modified().ok()?;
    let now = Instant::now();
    Some((stamp, now + LEASE.checked_sub(stamp.elapsed().ok()?)?))
}

tokio::task_local! {pub(crate) static REFRESH_EPOCH: u64;}

#[derive(Clone)]
pub(crate) struct Link(Option<Arc<Monitor>>);

impl Link {
    pub fn new() -> Self {
        use std::sync::mpsc::{RecvTimeoutError, sync_channel};
        let Some(path) = std::env::var_os("KIXDNS_LINK_FILE") else {
            return Self(None);
        };
        let monitor = Arc::new(Monitor {
            domestic: list("KIXDNS_LOCAL_UPSTREAMS", ""),
            rules: list("KIXDNS_LOCAL_RULES", "cn,baidu,direct,ddns"),
            epoch: AtomicU64::new(0),
            barrier: RwLock::new(()),
            notify: watch::channel(()).0,
        });
        // A stalled mount must not prevent expiry. Never queue old observations.
        let (tx, rx) = sync_channel(0);
        let weak = Arc::downgrade(&monitor);
        std::thread::spawn(move || {
            while weak.strong_count() != 0 && tx.send(sample(path.as_ref())).is_ok() {
                std::thread::sleep(INTERVAL);
            }
        });
        let weak = Arc::downgrade(&monitor);
        std::thread::spawn(move || {
            let mut deadline: Option<Instant> = None;
            let mut last = None;
            loop {
                let wait =
                    deadline.map_or(INTERVAL, |d| d.saturating_duration_since(Instant::now()));
                let result = rx.recv_timeout(wait);
                let Some(m) = weak.upgrade() else { break };
                match result {
                    Ok(Some((stamp, until))) if last != Some(stamp) => {
                        last = Some(stamp);
                        deadline = Some(until);
                    }
                    Ok(None) | Err(RecvTimeoutError::Disconnected) => deadline = None,
                    _ => {}
                }
                deadline = deadline.filter(|d| *d > Instant::now());
                let online = deadline.is_some();
                if online != (m.epoch.load(Ordering::Acquire) % 2 == 1) {
                    let epoch = {
                        let _guard = m.barrier.write().unwrap();
                        m.epoch.fetch_add(1, Ordering::AcqRel) + 1
                    };
                    m.notify.send_replace(());
                    tracing::info!(online, epoch, "DNS link transition");
                }
                if matches!(result, Err(RecvTimeoutError::Disconnected)) {
                    break;
                }
            }
        });
        Self(Some(monitor))
    }

    pub fn enabled(&self) -> bool {
        self.0.is_some()
    }
    pub fn current(&self) -> u64 {
        self.0
            .as_ref()
            .map_or(1, |m| m.epoch.load(Ordering::Acquire))
    }
    pub fn offline(&self) -> bool {
        self.current().is_multiple_of(2)
    }
    pub fn domestic(&self, rule: &str, upstream: &str) -> bool {
        self.0.as_ref().is_some_and(|m| {
            m.rules.iter().any(|s| s == rule)
                && upstream
                    .split(',')
                    .all(|u| m.domestic.iter().any(|s| s == u.trim()))
        })
    }

    // A transition waits for synchronous poll sections, never for network I/O.
    // Spawned transport futures need their own barrier because abort is asynchronous.
    pub fn guard<F: Future>(
        self,
        epoch: u64,
        future: F,
    ) -> impl Future<Output = Option<F::Output>> {
        async move {
            let Some(m) = self.0.as_ref() else {
                return Some(future.await);
            };
            let mut rx = m.notify.subscribe();
            tokio::pin!(future);
            let guarded = poll_fn(|cx| {
                let _permit = m.barrier.read().unwrap();
                if self.current() != epoch {
                    return Poll::Ready(None);
                }
                future.as_mut().poll(cx).map(Some)
            });
            tokio::pin!(guarded);
            loop {
                tokio::select! {
                    biased;
                    _ = rx.changed() => if self.current() != epoch { return None; },
                    done = &mut guarded => return done,
                }
            }
        }
    }
}
