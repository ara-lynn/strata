//! File-change notifications, independent of game catalogs. macOS uses kqueue;
//! other platforms retain a background polling fallback.
#[cfg(target_os = "macos")]
use std::{path::Path, sync::Arc};
use std::{path::PathBuf, time::Duration};
#[derive(Clone)]
pub struct Events {
    #[cfg(target_os = "macos")]
    native: Option<Arc<mac::Queue>>,
}
pub struct Registrations {
    #[cfg(target_os = "macos")]
    files: Vec<std::fs::File>,
}
impl Events {
    pub fn open(paths: &[PathBuf]) -> (Self, Registrations) {
        #[cfg(target_os = "macos")]
        if !paths.is_empty()
            && let Ok(queue) = mac::Queue::new()
            && let Ok(files) = queue.arm(paths)
        {
            return (
                Self {
                    native: Some(Arc::new(queue)),
                },
                Registrations { files },
            );
        }
        #[cfg(not(target_os = "macos"))]
        let _ = paths;
        (
            Self {
                #[cfg(target_os = "macos")]
                native: None,
            },
            Registrations {
                #[cfg(target_os = "macos")]
                files: Vec::new(),
            },
        )
    }
    pub fn native(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.native.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }
    pub fn wait(&self) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        if let Some(queue) = &self.native {
            return queue.wait();
        }
        std::thread::park_timeout(Duration::from_millis(500));
        Ok(())
    }
    pub fn rearm(
        &self,
        paths: &[PathBuf],
        registrations: &mut Registrations,
    ) -> std::io::Result<()> {
        #[cfg(target_os = "macos")]
        if let Some(queue) = &self.native {
            registrations.files = queue.arm(paths)?;
        }
        #[cfg(not(target_os = "macos"))]
        let _ = (paths, registrations);
        Ok(())
    }
    pub fn wake(&self) {
        #[cfg(target_os = "macos")]
        if let Some(queue) = &self.native {
            queue.wake();
        }
    }
}
#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use std::{
        collections::HashSet,
        fs::{File, OpenOptions},
        io::{self, Read, Write},
        mem::MaybeUninit,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::{fs::OpenOptionsExt, net::UnixStream},
        },
        ptr,
    };
    pub struct Queue {
        queue: OwnedFd,
        read: UnixStream,
        write: UnixStream,
    }
    impl Queue {
        pub fn new() -> io::Result<Self> {
            // SAFETY: kqueue has no pointer arguments and returns a new owned fd.
            let fd = unsafe { libc::kqueue() };
            if fd < 0 {
                return Err(io::Error::last_os_error());
            }
            // SAFETY: the nonnegative fd is newly created and owned only here.
            let queue = unsafe { OwnedFd::from_raw_fd(fd) };
            let (read, write) = UnixStream::pair()?;
            read.set_nonblocking(true)?;
            write.set_nonblocking(true)?;
            let result = Self { queue, read, write };
            result.register(result.read.as_raw_fd(), libc::EVFILT_READ, 0)?;
            Ok(result)
        }
        fn register(&self, fd: i32, filter: i16, fflags: u32) -> io::Result<()> {
            let change = libc::kevent {
                ident: fd as usize,
                filter,
                flags: libc::EV_ADD | libc::EV_CLEAR,
                fflags,
                data: 0,
                udata: ptr::null_mut(),
            };
            // SAFETY: change is initialized and valid for this synchronous call.
            // No event output is requested and no user pointer is retained.
            let n = unsafe {
                libc::kevent(
                    self.queue.as_raw_fd(),
                    &change,
                    1,
                    ptr::null_mut(),
                    0,
                    ptr::null(),
                )
            };
            if n < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        }
        pub fn arm(&self, paths: &[PathBuf]) -> io::Result<Vec<File>> {
            // Watch both files (in-place writes) and directories (atomic replacement).
            let mut targets: HashSet<&Path> = paths.iter().map(PathBuf::as_path).collect();
            targets.extend(paths.iter().filter_map(|p| p.parent()));
            let mut files = Vec::new();
            for path in targets {
                let Ok(file) = OpenOptions::new()
                    .read(true)
                    .custom_flags(libc::O_EVTONLY)
                    .open(path)
                else {
                    continue;
                };
                self.register(
                    file.as_raw_fd(),
                    libc::EVFILT_VNODE,
                    libc::NOTE_WRITE
                        | libc::NOTE_EXTEND
                        | libc::NOTE_DELETE
                        | libc::NOTE_RENAME
                        | libc::NOTE_REVOKE,
                )?;
                files.push(file);
            }
            if files.is_empty() {
                return Err(io::Error::new(io::ErrorKind::NotFound, "no watched files"));
            }
            Ok(files)
        }
        pub fn wait(&self) -> io::Result<()> {
            self.receive(None).map(|_| ())
        }
        #[cfg(test)]
        pub fn wait_for(&self, duration: Duration) -> io::Result<bool> {
            self.receive(Some(duration))
        }
        fn receive(&self, timeout: Option<Duration>) -> io::Result<bool> {
            loop {
                let mut event = MaybeUninit::<libc::kevent>::uninit();
                let deadline = timeout.map(|d| libc::timespec {
                    tv_sec: d.as_secs() as libc::time_t,
                    tv_nsec: d.subsec_nanos().into(),
                });
                let deadline_ptr = deadline.as_ref().map_or(ptr::null(), std::ptr::from_ref);
                // SAFETY: the output slot can hold one event. The returned bytes
                // need not be inspected; all watched paths are checked by the caller.
                let n = unsafe {
                    libc::kevent(
                        self.queue.as_raw_fd(),
                        ptr::null(),
                        0,
                        event.as_mut_ptr(),
                        1,
                        deadline_ptr,
                    )
                };
                if n < 0 {
                    let error = io::Error::last_os_error();
                    if error.kind() == io::ErrorKind::Interrupted {
                        continue;
                    }
                    return Err(error);
                }
                if n > 0 {
                    let mut bytes = [0; 128];
                    let mut read = &self.read;
                    while read.read(&mut bytes).is_ok_and(|n| n > 0) {}
                    return Ok(true);
                }
                return Ok(false);
            }
        }
        pub fn wake(&self) {
            let mut write = &self.write;
            let _ = write.write(&[1]);
        }
    }
}
#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    #[test]
    fn native_wait_is_idle_until_write_or_explicit_wake() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("asset");
        std::fs::write(&path, b"before").unwrap();
        let (events, _files) = Events::open(std::slice::from_ref(&path));
        assert!(events.native());
        let waiter = events.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            waiter.wait().unwrap();
            tx.send(()).unwrap();
        });
        assert!(rx.recv_timeout(Duration::from_millis(60)).is_err());
        std::fs::write(path, b"after").unwrap();
        rx.recv_timeout(Duration::from_secs(2)).unwrap();
        thread.join().unwrap();
        events.wake();
        assert!(
            events
                .native
                .as_ref()
                .unwrap()
                .wait_for(Duration::from_secs(2))
                .unwrap()
        );
    }
    #[test]
    fn atomic_replacement_can_be_rearmed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("asset");
        std::fs::write(&path, b"before").unwrap();
        let (events, mut files) = Events::open(std::slice::from_ref(&path));
        assert!(events.native());
        let next = dir.path().join("temporary");
        std::fs::write(&next, b"new").unwrap();
        std::fs::rename(next, &path).unwrap();
        assert!(
            events
                .native
                .as_ref()
                .unwrap()
                .wait_for(Duration::from_secs(2))
                .unwrap()
        );
        events
            .rearm(std::slice::from_ref(&path), &mut files)
            .unwrap();
        std::fs::write(&path, b"changed again").unwrap();
        assert!(
            events
                .native
                .as_ref()
                .unwrap()
                .wait_for(Duration::from_secs(2))
                .unwrap()
        );
    }
}
