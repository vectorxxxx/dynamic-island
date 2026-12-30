//! The wake channel carries no paths. A bounded set coalesces changes even
//! while the observer is reading a previous batch.
use notify::{RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{mpsc, Arc, Mutex},
    time::Duration,
};

const LIMIT: usize = 256;
const MERGE: Duration = Duration::from_millis(120);

#[derive(Default)]
pub(super) struct Batch {
    pub paths: HashSet<PathBuf>,
    pub rescan: bool,
    pub broken: bool,
}

impl Batch {
    fn record(&mut self, event: notify::Result<notify::Event>) -> bool {
        match event {
            Err(_) => self.broken = true,
            Ok(event) if event.need_rescan() => self.rescan = true,
            Ok(event) if event.kind.is_access() => return false,
            Ok(event) => {
                for path in event.paths {
                    if path.extension().is_some_and(|e| e == "jsonl") {
                        self.paths.insert(path);
                        if self.paths.len() > LIMIT {
                            self.paths.clear();
                            self.rescan = true;
                            break;
                        }
                    } else if event.kind.is_remove()
                        || event.kind.is_create()
                        || matches!(
                            event.kind,
                            notify::EventKind::Modify(notify::event::ModifyKind::Name(_))
                        )
                    {
                        // Directory rotation can bring in already populated trees.
                        if path.extension().is_none() || path.is_dir() {
                            self.rescan = true;
                        }
                    }
                }
            }
        }
        self.broken || self.rescan || !self.paths.is_empty()
    }
}

pub(super) struct Changes {
    _watcher: RecommendedWatcher,
    rx: mpsc::Receiver<()>,
    pending: Arc<Mutex<Batch>>,
}

impl Changes {
    pub(super) fn new(roots: &[&Path]) -> Option<Self> {
        let (tx, rx) = mpsc::sync_channel(1);
        let pending = Arc::new(Mutex::new(Batch::default()));
        let queued = pending.clone();
        let mut watcher = notify::recommended_watcher(move |event| {
            if queued.lock().unwrap().record(event) {
                let _ = tx.try_send(());
            }
        })
        .ok()?;
        let mut watched = false;
        for root in roots.iter().filter(|p| p.is_dir()) {
            watcher.watch(root, RecursiveMode::Recursive).ok()?;
            watched = true;
        }
        watched.then_some(Self {
            _watcher: watcher,
            rx,
            pending,
        })
    }

    pub(super) fn wait(&self, timeout: Duration) -> Batch {
        match self.rx.recv_timeout(timeout) {
            Ok(()) => {
                // Fixed deadline: a busy writer cannot postpone the next read.
                std::thread::sleep(MERGE);
                let mut pending = self.pending.lock().unwrap();
                let _ = self.rx.try_recv();
                std::mem::take(&mut *pending)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => Batch::default(),
            Err(_) => Batch {
                broken: true,
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn burst_coalesces_and_overflow_requests_reconciliation() {
        let mut batch = Batch::default();
        let event = |i| Ok(notify::Event::default().add_path(PathBuf::from(format!("{i}.jsonl"))));
        for _ in 0..500 {
            batch.record(event(0));
        }
        assert_eq!(batch.paths.len(), 1);
        for i in 1..=LIMIT {
            batch.record(event(i));
        }
        assert!(batch.rescan && batch.paths.is_empty());
        batch.record(Err(notify::Error::generic("disconnected")));
        assert!(batch.broken);
    }

    #[test]
    fn nested_transcript_wakes_idle_scan() {
        let root = std::env::temp_dir().join(format!("island-change-{}", std::process::id()));
        let nested = root.join("2026/12/24");
        std::fs::create_dir_all(&nested).unwrap();
        let changes = Changes::new(&[&root]).unwrap();
        let file = nested.join("sample.jsonl");
        std::fs::write(&file, "{}").unwrap();
        let start = std::time::Instant::now();
        let batch = changes.wait(Duration::from_secs(3));
        assert!(batch.paths.contains(&file) || batch.rescan);
        println!("watch latency {:?}", start.elapsed());
        drop(changes);
        std::fs::remove_file(file).unwrap();
        for path in nested.ancestors().take(4) {
            std::fs::remove_dir(path).unwrap();
        }
    }
}
