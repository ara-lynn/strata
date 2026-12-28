//! Native file events and debounced background loading; no frame-loop file I/O.
use crate::game_data::{GamePack, LiveData};
use std::{
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, SystemTime},
};
pub enum Event {
    Ready(Arc<LiveData>),
    RestartRequired,
    Failed(String),
}
pub struct Watcher {
    ready: Arc<Mutex<Option<Event>>>,
    stop: Arc<AtomicBool>,
    force: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
    events: crate::engine::fs_events::Events,
}
type Stamp = Vec<(PathBuf, Option<(u64, SystemTime)>)>;
fn stamp(paths: &[PathBuf]) -> Stamp {
    paths
        .iter()
        .map(|path| {
            let meta = std::fs::metadata(path)
                .ok()
                .and_then(|m| Some((m.len(), m.modified().ok()?)));
            (path.clone(), meta)
        })
        .collect()
}
impl Watcher {
    pub fn start() -> Self {
        Self::for_pack(crate::game_data::initial())
    }
    pub fn for_pack(pack: &GamePack) -> Self {
        let ready = Arc::new(Mutex::new(None));
        let stop = Arc::new(AtomicBool::new(false));
        let force = Arc::new(AtomicBool::new(true));
        let initial_stamp = stamp(&pack.watch_paths);
        let (events, mut registrations) = crate::engine::fs_events::Events::open(&pack.watch_paths);
        let worker = if pack.watch_paths.is_empty() {
            None
        } else {
            let root = pack.root.clone();
            let overlay = pack.catalog_override.clone();
            let base = pack.frozen_clone();
            let paths = pack.watch_paths.clone();
            let notifications = events.clone();
            let initial_live = pack.live.clone();
            let cancelled = stop.clone();
            let requested = force.clone();
            let latest = ready.clone();
            Some(
                thread::Builder::new()
                    .name("strata-content".into())
                    .spawn(move || {
                        let mut seen = initial_stamp;
                        let mut previous = seen.clone();
                        let mut settling = false;
                        let mut native_armed = notifications.native();
                        let mut first_scan = true;
                        let mut dirty = false;
                        while !cancelled.load(Ordering::Relaxed) {
                            if native_armed && !settling && !requested.load(Ordering::Acquire) {
                                if notifications.wait().is_err() {
                                    native_armed = false;
                                    thread::park_timeout(Duration::from_millis(500));
                                    continue;
                                }
                                dirty = true;
                                thread::park_timeout(Duration::from_millis(150));
                            } else {
                                thread::park_timeout(Duration::from_millis(if native_armed {
                                    150
                                } else {
                                    500
                                }));
                            }
                            if cancelled.load(Ordering::Relaxed) {
                                break;
                            }
                            native_armed = notifications.rearm(&paths, &mut registrations).is_ok()
                                && notifications.native();
                            let now = stamp(&paths);
                            let forced = requested.swap(false, Ordering::Relaxed);
                            if !forced && ((!dirty && now == seen) || now != previous) {
                                settling = dirty || now != seen;
                                previous = now;
                                continue;
                            }
                            let next = GamePack::load(root.as_deref(), overlay.as_deref());
                            // A save in progress must not commit a mixed set of files.
                            if stamp(&paths) != now {
                                settling = true;
                                previous = now;
                                continue;
                            }
                            seen = now.clone();
                            previous = now;
                            let event = match next {
                                Ok(next) if next.frozen_clone() == base => {
                                    if first_scan && next.live == initial_live {
                                        None
                                    } else {
                                        Some(Event::Ready(next.live))
                                    }
                                }
                                Ok(_) => Some(Event::RestartRequired),
                                Err(error) => Some(Event::Failed(format!("{error:#}"))),
                            };
                            first_scan = false;
                            dirty = false;
                            native_armed = notifications.rearm(&paths, &mut registrations).is_ok()
                                && notifications.native();
                            let post_arm = stamp(&paths);
                            settling = post_arm != seen;
                            if settling {
                                previous = post_arm;
                            }
                            // Keep only the newest result while the window is occluded.
                            if let Some(event) = event {
                                *latest.lock().expect("content result") = Some(event);
                            }
                        }
                    })
                    .expect("content worker"),
            )
        };
        Self {
            ready,
            stop,
            force,
            worker,
            events,
        }
    }
    pub fn poll(&self) -> Option<Event> {
        self.ready.try_lock().ok()?.take()
    }
    pub fn request(&self) {
        self.force.store(true, Ordering::Release);
        self.events.wake();
        if let Some(worker) = &self.worker {
            worker.thread().unpark();
        }
    }
}
impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.events.wake();
        if let Some(worker) = self.worker.take() {
            worker.thread().unpark();
            let _ = worker.join();
        }
    }
}
