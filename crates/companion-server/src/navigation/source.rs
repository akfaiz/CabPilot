//! Where the route data of a map comes from.

use std::fmt;
use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime};

use map_route::{RouteGraph, Router};

/// Where the router for a map comes from.
pub trait RouteSource: Send + Sync + fmt::Debug {
    /// The router for the map identified by `source_map_id` (a snapshot's
    /// `sourceMapId`), if this PC has route data built from exactly those
    /// files. Loading may take a while: it may start in the background and
    /// answer `None` until it is done.
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>>;
}

/// No route data anywhere.
#[derive(Debug, Default)]
pub struct NoRoutes;

impl RouteSource for NoRoutes {
    fn router(&self, _source_map_id: &str) -> Option<Arc<Router>> {
        None
    }
}

/// Suffix of a route graph file: `<package>.pmtiles.cabroute`, beside its package.
pub const GRAPH_SUFFIX: &str = ".cabroute";

/// Route data in a folder: the graph file built for the map the game runs.
///
/// A graph is large and takes a moment to read, so it is loaded on a thread of
/// its own; until it is done [`RouteSource::router`] answers `None` and the
/// route says there is no data yet. One graph is kept: the one for the map
/// that was asked for last.
#[derive(Debug)]
pub struct FolderRoutes {
    dir: PathBuf,
    recheck: Duration,
    state: Arc<Mutex<Loaded>>,
}

#[derive(Debug, Default)]
struct Loaded {
    id: Option<String>,
    router: Option<Arc<Router>>,
    /// The file `router` was read from, and what it looked like then.
    file: Option<FileStamp>,
    loading: bool,
    /// When the folder was last searched without finding the map's graph, or
    /// the loaded file was last looked at.
    checked: Option<(String, Instant)>,
}

/// The identity of the map the graph file at `path` was built for, from its first
/// bytes. `None` when there is no such file, or it is not one this version reads.
pub fn graph_source(path: &Path) -> Option<String> {
    let mut head = Vec::with_capacity(map_route::HEAD_BYTES);
    fs::File::open(path)
        .ok()?
        .take(map_route::HEAD_BYTES as u64)
        .read_to_end(&mut head)
        .ok()?;
    map_route::peek_source_map_id(&head)
}

/// A graph file and what it looked like: its path, modification time and size.
type FileStamp = (PathBuf, SystemTime, u64);

/// A graph read from its file.
struct Read {
    router: Router,
    file: FileStamp,
}

impl FolderRoutes {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self::with_recheck(dir, LOOK_AGAIN_AFTER)
    }

    /// As [`FolderRoutes::new`], looking at the folder again after `recheck` instead of the usual 5 s.
    pub fn with_recheck(dir: impl Into<PathBuf>, recheck: Duration) -> Self {
        Self {
            dir: dir.into(),
            recheck,
            state: Arc::default(),
        }
    }

    /// The graph files in `dir` built for `source_map_id`, the newest first.
    /// Several can exist for one map (one for each profile that plays with the
    /// same mods), and the newest is the one to trust.
    fn candidates(dir: &Path, source_map_id: &str) -> Vec<FileStamp> {
        let mut found = Vec::new();
        for entry in fs::read_dir(dir)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
        {
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            if !name.ends_with(GRAPH_SUFFIX) {
                continue;
            }
            if graph_source(&entry.path()).as_deref() != Some(source_map_id) {
                continue;
            }
            if let Some((modified, len)) = fs::metadata(entry.path())
                .ok()
                .and_then(|m| Some((m.modified().ok()?, m.len())))
            {
                found.push((entry.path(), modified, len));
            }
        }
        // Newest first; the name settles a tie, so the choice never depends on
        // the order the folder lists its files in.
        found.sort_by(|a, b| (b.1, &b.0).cmp(&(a.1, &a.0)));
        found
    }

    /// The newest readable graph file in `dir` built for `source_map_id`, read
    /// in full. `None` when there is none, or when the newest readable one is
    /// `known`, the file already in use.
    fn load(dir: &Path, source_map_id: &str, known: Option<&FileStamp>) -> Option<Read> {
        for file in Self::candidates(dir, source_map_id) {
            if known == Some(&file) {
                return None;
            }
            let Some(graph) = fs::read(&file.0)
                .ok()
                .and_then(|bytes| RouteGraph::from_bytes(&bytes).ok())
            else {
                continue;
            };
            return Some(Read {
                router: Router::new(graph),
                file,
            });
        }
        None
    }

    /// Look for the graph for `id` on a thread of its own, and read it if it
    /// is not the one in use. A graph that cannot be read leaves the one in
    /// use where it is.
    fn start_loading(&self, state: &mut Loaded, id: &str) {
        state.loading = true;
        let known = state
            .file
            .clone()
            .filter(|_| state.id.as_deref() == Some(id));
        let (dir, id, shared) = (self.dir.clone(), id.to_owned(), Arc::clone(&self.state));
        let spawned = std::thread::Builder::new()
            .name("cabpilot-route-data".into())
            .spawn(move || {
                let read = Self::load(&dir, &id, known.as_ref());
                let mut state = shared.lock().unwrap_or_else(PoisonError::into_inner);
                state.loading = false;
                state.checked = Some((id.clone(), Instant::now()));
                if let Some(read) = read {
                    state.id = Some(id);
                    state.router = Some(Arc::new(read.router));
                    state.file = Some(read.file);
                }
            });
        if spawned.is_err() {
            state.loading = false;
        }
    }
}

/// How long to wait before looking again for a graph that was not there, and
/// before checking whether the file in use was built again.
const LOOK_AGAIN_AFTER: Duration = Duration::from_secs(5);

impl RouteSource for FolderRoutes {
    fn router(&self, source_map_id: &str) -> Option<Arc<Router>> {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let due = !state.loading
            && state
                .checked
                .as_ref()
                .is_none_or(|(id, at)| id != source_map_id || at.elapsed() >= self.recheck);
        let in_use = state
            .router
            .clone()
            .filter(|_| state.id.as_deref() == Some(source_map_id));
        if let Some(router) = in_use {
            // The map was built again: the newest file is another one. Serve
            // the old graph until the new one is read.
            if due {
                self.start_loading(&mut state, source_map_id);
            }
            return Some(router);
        }
        if due {
            self.start_loading(&mut state, source_map_id);
        }
        None
    }
}
