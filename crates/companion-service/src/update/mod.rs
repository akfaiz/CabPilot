//! Updating the desktop app from the releases on GitHub.
//!
//! Once a day, if the switch is on, the newest release is looked up. Nothing is downloaded until the administrator
//! asks. Then the file for this system is fetched, checked against the size and SHA-256 GitHub gives for it, and made
//! ready: on Linux it takes the place of the running AppImage, on Windows it is the installer. Starting it is the
//! app's part ([`ReadyUpdate`]), once it has closed.
//!
//! Only a copy that an installer or an AppImage put there can update itself ([`UpdateTarget`]).

mod github;
mod release;

use std::fmt;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use companion_server::switch::KeptSwitch;
use sha2::{Digest as _, Sha256};
use tokio::runtime::Handle;

use crate::problem::{CommandError, UpdateProblem};
use release::{Offer, Version};

pub(crate) use github::GitHub;
pub use release::release_page;

/// How long an answer is good for, and how soon to ask again after none came.
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
/// The most an answer about releases may be; ten of them are about 80 KiB.
const MAX_ANSWER_BYTES: u64 = 2 * 1024 * 1024;

/// How this copy of the app was installed, which is how it is updated.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UpdateTarget {
    /// By the Windows installer.
    WindowsInstaller,
    /// It is this AppImage.
    AppImage(PathBuf),
}

impl UpdateTarget {
    fn file_name(&self, version: Version) -> String {
        match self {
            Self::WindowsInstaller => format!("cabpilot-{version}-windows-x86_64-setup.exe"),
            Self::AppImage(_) => format!("cabpilot-{version}-linux-x86_64.AppImage"),
        }
    }
}

/// What is known of a newer version, and what is being done about it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum UpdateState {
    /// This copy cannot update itself.
    #[default]
    Unsupported,
    /// Not looked yet.
    Unknown,
    Checking,
    /// There was no newer version when last looked.
    Current,
    Available {
        version: String,
    },
    Downloading {
        version: String,
        percent: u8,
    },
    /// The app closes and starts again as this version.
    Restarting {
        version: String,
    },
    /// The last thing that was asked for failed. With a `version`, updating to it can be tried again.
    Failed {
        version: Option<String>,
        problem: UpdateProblem,
    },
}

/// The updater as the UI shows it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UpdateStatus {
    pub state: UpdateState,
    /// A newer version is looked for once a day.
    pub automatic: bool,
}

/// What to start once the app has closed, to have the new version running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadyUpdate {
    pub program: PathBuf,
    pub arguments: Vec<&'static str>,
}

pub(crate) type Receive<'a> = dyn FnMut(&[u8]) -> Result<(), UpdateProblem> + 'a;

/// Where the releases come from. Tests put a stand-in here.
pub(crate) trait UpdateSource: fmt::Debug + Send + Sync {
    /// Hands the content of `url` to `receive`, piece by piece. More than `limit` bytes are an error. Blocks.
    fn get(&self, url: &str, limit: u64, receive: &mut Receive<'_>) -> Result<(), UpdateProblem>;
}

#[derive(Debug, Default)]
struct Inner {
    state: UpdateState,
    /// The newer version that was found, until the app is that version.
    offer: Option<Offer>,
    /// One thing at a time: looking or downloading.
    busy: bool,
    next_check: Option<Instant>,
    ready: Option<ReadyUpdate>,
}

#[derive(Debug)]
pub(crate) struct Updater {
    target: UpdateTarget,
    installed: Version,
    /// Where the Windows installer is kept until it runs.
    folder: PathBuf,
    source: Box<dyn UpdateSource>,
    automatic: KeptSwitch,
    runtime: Handle,
    inner: Mutex<Inner>,
}

impl Updater {
    /// `None` if the installed version cannot be compared.
    pub(crate) fn new(
        target: UpdateTarget,
        installed: &str,
        data_dir: &Path,
        source: Box<dyn UpdateSource>,
        runtime: Handle,
    ) -> Option<Arc<Self>> {
        Some(Arc::new(Self {
            target,
            installed: Version::parse(installed)?,
            folder: data_dir.join("updates"),
            source,
            automatic: KeptSwitch::open(data_dir.join("update-check.json")),
            runtime,
            inner: Mutex::new(Inner {
                state: UpdateState::Unknown,
                ..Inner::default()
            }),
        }))
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub(crate) fn status(&self) -> UpdateStatus {
        UpdateStatus {
            state: self.inner().state.clone(),
            automatic: self.automatic.is_on(),
        }
    }

    pub(crate) fn ready(&self) -> Option<ReadyUpdate> {
        self.inner().ready.clone()
    }

    pub(crate) fn set_automatic(self: &Arc<Self>, on: bool) -> Result<(), CommandError> {
        let kept = self.automatic.set(on);
        self.check_if_due();
        kept.map_err(|_| CommandError::SwitchNotSaved)
    }

    /// Look for a newer version now, if the switch is on and it was not done lately.
    pub(crate) fn check_if_due(self: &Arc<Self>) {
        let due = self
            .inner()
            .next_check
            .is_none_or(|next| Instant::now() >= next);
        if due && self.automatic.is_on() {
            self.check();
        }
    }

    /// Look for a newer version now, in the background.
    pub(crate) fn check(self: &Arc<Self>) {
        {
            let mut inner = self.inner();
            if inner.busy || inner.ready.is_some() {
                return;
            }
            inner.busy = true;
            // A version already found stays on offer while it is looked whether there is a newer one still.
            if inner.offer.is_none() {
                inner.state = UpdateState::Checking;
            }
        }
        let updater = Arc::clone(self);
        self.runtime.spawn_blocking(move || {
            // What the last update left. The installer that started this copy may still have held it.
            let _ = fs::remove_dir_all(&updater.folder);
            let found = updater.look();
            let mut inner = updater.inner();
            inner.busy = false;
            let wait = if found.is_ok() {
                CHECK_EVERY
            } else {
                RETRY_AFTER
            };
            inner.next_check = Some(Instant::now() + wait);
            match found {
                Ok(offer) => {
                    inner.state = offer.as_ref().map_or(UpdateState::Current, |offer| {
                        UpdateState::Available {
                            version: offer.version.to_string(),
                        }
                    });
                    inner.offer = offer;
                }
                Err(problem) if inner.offer.is_none() => {
                    inner.state = UpdateState::Failed {
                        version: None,
                        problem,
                    };
                }
                Err(_) => {}
            }
        });
    }

    fn look(&self) -> Result<Option<Offer>, UpdateProblem> {
        let mut answer = Vec::new();
        self.source
            .get(&self.installed.feed(), MAX_ANSWER_BYTES, &mut |bytes| {
                answer.extend_from_slice(bytes);
                Ok(())
            })?;
        release::newest(&answer, self.installed, |version| {
            self.target.file_name(version)
        })
        .map_err(|_| UpdateProblem::Unreadable)
    }

    /// Fetch the version on offer and make it ready, in the background.
    pub(crate) fn install(self: &Arc<Self>) -> Result<(), CommandError> {
        let offer = {
            let mut inner = self.inner();
            if inner.busy || inner.ready.is_some() {
                return Err(CommandError::UpdateUnavailable);
            }
            let offer = inner.offer.clone().ok_or(CommandError::UpdateUnavailable)?;
            inner.busy = true;
            inner.state = UpdateState::Downloading {
                version: offer.version.to_string(),
                percent: 0,
            };
            offer
        };
        let updater = Arc::clone(self);
        self.runtime.spawn_blocking(move || {
            let made = updater.fetch(&offer);
            let version = offer.version.to_string();
            let mut inner = updater.inner();
            inner.busy = false;
            match made {
                Ok(ready) => {
                    inner.ready = Some(ready);
                    inner.state = UpdateState::Restarting { version };
                }
                Err(problem) => {
                    inner.state = UpdateState::Failed {
                        version: Some(version),
                        problem,
                    };
                }
            }
        });
        Ok(())
    }

    fn fetch(&self, offer: &Offer) -> Result<ReadyUpdate, UpdateProblem> {
        match &self.target {
            UpdateTarget::WindowsInstaller => {
                let installer = self.folder.join(&offer.file);
                self.download(offer, &installer, &self.folder)?;
                Ok(ReadyUpdate {
                    program: installer,
                    // Silent; waits for this app to close, then starts the new one (packaging/windows/cabpilot.nsi).
                    arguments: vec!["/S", "/UPDATE"],
                })
            }
            UpdateTarget::AppImage(image) => {
                // The path stays as it is, version and all: Steam and the player's shortcuts start it by that.
                let image = fs::canonicalize(image).unwrap_or_else(|_| image.clone());
                let folder = image.parent().unwrap_or(Path::new("/"));
                self.download(offer, &image, folder)?;
                Ok(ReadyUpdate {
                    program: image,
                    arguments: Vec::new(),
                })
            }
        }
    }

    /// Puts the file at `target`, in `folder`, only once all of it is there and it is the right one.
    fn download(&self, offer: &Offer, target: &Path, folder: &Path) -> Result<(), UpdateProblem> {
        let not_written = |error: io::Error| UpdateProblem::NotWritten {
            folder: folder.to_path_buf(),
            detail: error.to_string(),
        };
        fs::create_dir_all(folder).map_err(not_written)?;
        // In the same folder, so that it takes the place of `target` in one step.
        let partial = Partial(folder.join(format!(".{}.part", offer.file)));
        match fs::remove_file(&partial.0) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(not_written(error));
            }
            _ => {}
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o755);
        let mut file = options.open(&partial.0).map_err(not_written)?;

        let mut hasher = Sha256::new();
        let mut received = 0u64;
        self.source.get(&offer.url(), offer.size, &mut |bytes| {
            file.write_all(bytes).map_err(not_written)?;
            hasher.update(bytes);
            received += bytes.len() as u64;
            let percent = u8::try_from(received * 100 / offer.size).unwrap_or(100);
            if let UpdateState::Downloading { percent: shown, .. } = &mut self.inner().state {
                *shown = percent;
            }
            Ok(())
        })?;
        if received != offer.size || hasher.finalize().as_slice() != offer.sha256 {
            return Err(UpdateProblem::Damaged);
        }
        file.sync_all().map_err(not_written)?;
        drop(file);
        fs::rename(&partial.0, target).map_err(not_written)
    }
}

/// A file that is taken away again unless it was given its real name.
struct Partial(PathBuf);

impl Drop for Partial {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

#[cfg(test)]
mod tests;
