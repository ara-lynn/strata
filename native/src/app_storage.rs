use crate::App;
use anyhow::{Result, anyhow};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use strata_native::{save::Snapshot, simulation::Simulation};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MapAction {
    Load,
    Close,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DraftChoice {
    Save,
    Discard,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MapRequest {
    Confirm(MapAction),
    AfterStorage(MapAction),
    Exit,
}

pub(super) enum Storage {
    Idle,
    Checkpoint,
    Writing {
        revision: u64,
        result: Receiver<Result<()>>,
    },
    Loading(Receiver<Result<Simulation>>),
}

fn worker_result<T>(rx: &Receiver<Result<T>>) -> Option<Result<T>> {
    match rx.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(Err(anyhow!("операция прервана"))),
    }
}

impl App {
    pub(super) fn storage_blocks_input(&self) -> bool {
        self.map_request.is_some()
            || matches!(self.storage, Storage::Checkpoint | Storage::Loading(_))
    }

    fn finish_edit(&mut self) {
        self.editor.end(&mut self.sim);
        self.input = Default::default();
        self.right_down = false;
        self.ui_drag = None;
        self.pan = None;
    }

    pub(super) fn request_map_action(&mut self, action: MapAction) {
        match self.map_request {
            Some(MapRequest::Confirm(_) | MapRequest::Exit) => return,
            Some(MapRequest::AfterStorage(waiting))
                if action != MapAction::Close || waiting == action =>
            {
                return;
            }
            _ => {}
        }
        self.finish_edit();
        if !matches!(self.storage, Storage::Idle) {
            self.map_request = Some(MapRequest::AfterStorage(action));
        } else if self.editor.has_unsaved_changes() {
            self.map_request = Some(MapRequest::Confirm(action));
        } else {
            self.run_map_action(action);
        }
    }

    pub(super) fn confirm_map_action(&mut self, choice: DraftChoice) {
        let Some(MapRequest::Confirm(action)) = self.map_request else {
            return;
        };
        self.map_request = None;
        match choice {
            DraftChoice::Cancel => {}
            DraftChoice::Discard => self.run_map_action(action),
            DraftChoice::Save => {
                if !self.editor.paused && !self.stop_test() {
                    return;
                }
                if self.start_save() {
                    self.map_request = Some(MapRequest::AfterStorage(action));
                }
            }
        }
    }

    fn run_map_action(&mut self, action: MapAction) {
        match action {
            MapAction::Close => self.map_request = Some(MapRequest::Exit),
            MapAction::Load => {
                let path = self.save_path.clone();
                let (tx, rx) = mpsc::channel();
                self.storage = Storage::Loading(rx);
                self.status = "Загрузка…".into();
                std::thread::spawn(move || {
                    let _ = tx.send(Snapshot::read(&path).and_then(Snapshot::restore));
                });
            }
        }
    }

    pub(super) fn start_save(&mut self) -> bool {
        if !matches!(self.storage, Storage::Idle) || self.renderer.is_none() {
            return false;
        }
        self.finish_edit();
        self.pending_test = false;
        self.upload_water_edits();
        let r = self.renderer.as_mut().unwrap();
        r.water.begin_checkpoint(&r.device, &r.queue);
        self.storage = Storage::Checkpoint;
        self.status = "Сохранение…".into();
        true
    }

    fn capture_map(&mut self) -> Result<Option<Snapshot>> {
        let r = self.renderer.as_mut().unwrap();
        r.water.collect(&r.device, &mut self.sim.world)?;
        if r.water.checkpoint_ready() {
            Ok(Some(Snapshot::capture(&self.sim)?))
        } else {
            Ok(None)
        }
    }

    pub(super) fn poll_storage(&mut self) {
        match &self.storage {
            Storage::Idle => {}
            Storage::Checkpoint => match self.capture_map() {
                Ok(None) => {}
                Ok(Some(snapshot)) => {
                    self.editor.waiting = false;
                    let path = self.save_path.clone();
                    let (tx, result) = mpsc::channel();
                    self.storage = Storage::Writing {
                        revision: self.editor.map_revision(),
                        result,
                    };
                    std::thread::spawn(move || {
                        let _ = tx.send(snapshot.write(&path));
                    });
                }
                Err(error) => {
                    self.editor.waiting = false;
                    self.map_failed("Ошибка сохранения", error);
                }
            },
            Storage::Writing { revision, result } => {
                if let Some(result) = worker_result(result) {
                    match result {
                        Ok(()) => {
                            self.editor.mark_map_saved(*revision);
                            self.status = "Мир сохранён".into();
                            self.storage_completed();
                        }
                        Err(error) => self.map_failed("Ошибка сохранения", error),
                    }
                }
            }
            Storage::Loading(rx) => {
                if let Some(result) = worker_result(rx) {
                    match result {
                        Ok(sim) => {
                            self.replace_map(sim);
                            self.status = "Мир загружен".into();
                            self.storage_completed();
                        }
                        Err(error) => self.map_failed("Ошибка загрузки", error),
                    }
                }
            }
        }
    }

    fn storage_completed(&mut self) {
        self.storage = Storage::Idle;
        if let Some(MapRequest::AfterStorage(action)) = self.map_request.take() {
            self.request_map_action(action);
        }
    }

    fn map_failed(&mut self, message: &str, error: anyhow::Error) {
        self.storage = Storage::Idle;
        self.map_request = None;
        self.status = format!("{message}: {error}");
    }

    fn replace_map(&mut self, sim: Simulation) {
        self.sim = sim;
        self.test_snapshot = None;
        self.pending_test = false;
        self.editor_region = None;
        self.seed_input = None;
        self.preview_pending = false;
        let enabled = self.editor.enabled;
        let revision = self.editor.revision + 1;
        self.editor = Default::default();
        self.editor.enabled = enabled;
        self.editor.revision = revision;
        self.editor_saved_free = self.sim.free_camera;
        if enabled {
            self.sim.free_camera = true;
        }
        self.accumulator = 0.0;
        self.renderer.as_mut().unwrap().reset_world();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change_fog(app: &mut App, color: [u8; 3]) {
        let mut settings = app.sim.map_metadata.fog.clone();
        settings.caves.color = color;
        app.editor.set_fog(&mut app.sim, settings);
    }

    #[test]
    fn close_waits_for_an_in_flight_save() {
        let mut app = App::new();
        change_fog(&mut app, [1, 2, 3]);
        let (tx, result) = mpsc::channel();
        app.storage = Storage::Writing {
            revision: app.editor.map_revision(),
            result,
        };
        app.request_map_action(MapAction::Close);
        app.poll_storage();
        assert_eq!(
            app.map_request,
            Some(MapRequest::AfterStorage(MapAction::Close))
        );
        tx.send(Ok(())).unwrap();
        app.poll_storage();
        assert_eq!(app.map_request, Some(MapRequest::Exit));
        assert!(!app.editor.has_unsaved_changes());
    }

    #[test]
    fn close_confirms_edits_made_after_the_save_snapshot() {
        let mut app = App::new();
        change_fog(&mut app, [1, 2, 3]);
        let (tx, result) = mpsc::channel();
        app.storage = Storage::Writing {
            revision: app.editor.map_revision(),
            result,
        };
        change_fog(&mut app, [4, 5, 6]);
        app.request_map_action(MapAction::Close);
        tx.send(Ok(())).unwrap();
        app.poll_storage();
        assert_eq!(app.map_request, Some(MapRequest::Confirm(MapAction::Close)));
        assert_eq!(app.sim.map_metadata.fog.caves.color, [4, 5, 6]);
        assert!(app.editor.has_unsaved_changes());
    }

    #[test]
    fn interrupted_save_keeps_the_window_and_draft_open() {
        let mut app = App::new();
        change_fog(&mut app, [1, 2, 3]);
        let (tx, result) = mpsc::channel();
        app.storage = Storage::Writing {
            revision: app.editor.map_revision(),
            result,
        };
        app.request_map_action(MapAction::Close);
        drop(tx);
        app.poll_storage();
        assert!(app.map_request.is_none());
        assert!(app.status.contains("Ошибка сохранения"));
        assert!(app.editor.has_unsaved_changes());
    }
}
