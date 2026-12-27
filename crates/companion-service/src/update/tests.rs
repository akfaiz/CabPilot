use std::collections::HashMap;

use super::*;

const NEW: &[u8] = b"the new version";

/// Releases that are only here. An address that is not in the list cannot be reached.
#[derive(Debug, Default)]
struct Shelf(Arc<Mutex<HashMap<String, Vec<u8>>>>);

impl UpdateSource for Shelf {
    fn get(&self, url: &str, limit: u64, receive: &mut Receive<'_>) -> Result<(), UpdateProblem> {
        let content = self.0.lock().unwrap().get(url).cloned();
        let content = content.ok_or_else(|| UpdateProblem::Unreachable {
            detail: "offline".to_owned(),
        })?;
        if content.len() as u64 > limit {
            return Err(UpdateProblem::Unreadable);
        }
        content.chunks(4).try_for_each(receive)
    }
}

struct Bench {
    dir: PathBuf,
    shelf: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    updater: Arc<Updater>,
    _runtime: tokio::runtime::Runtime,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

impl Bench {
    /// An app of version 0.1.0 with its data in a folder of its own.
    fn new(label: &str, target: impl FnOnce(&Path) -> UpdateTarget) -> Self {
        let dir =
            std::env::temp_dir().join(format!("cabpilot-update-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let shelf = Shelf::default();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        Self {
            shelf: Arc::clone(&shelf.0),
            updater: Updater::new(
                target(&dir),
                "0.1.0",
                &dir,
                Box::new(shelf),
                runtime.handle().clone(),
            )
            .unwrap(),
            dir,
            _runtime: runtime,
        }
    }

    /// Put 0.2.0 on the shelf: GitHub speaks of `told`, and `served` is what the download brings.
    fn publish(&self, told: &[u8], served: &[u8]) {
        let version = Version::parse("0.2.0").unwrap();
        let name = self.updater.target.file_name(version);
        let digest: String = Sha256::digest(told)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let answer = serde_json::json!({
            "tag_name": "v0.2.0", "draft": false, "prerelease": false,
            "assets": [{ "name": name, "size": told.len(), "digest": format!("sha256:{digest}") }],
        });
        let mut shelf = self.shelf.lock().unwrap();
        shelf.insert(version.feed(), answer.to_string().into_bytes());
        shelf.insert(
            format!("https://github.com/akfaiz/CabPilot/releases/download/v0.2.0/{name}"),
            served.to_vec(),
        );
    }

    /// The state once nothing is going on any more.
    fn settled(&self) -> UpdateState {
        let started = Instant::now();
        while self.updater.inner().busy {
            assert!(started.elapsed() < Duration::from_secs(10), "still busy");
            std::thread::sleep(Duration::from_millis(2));
        }
        self.updater.status().state
    }

    fn check(&self) -> UpdateState {
        self.updater.check();
        self.settled()
    }

    fn install(&self) -> UpdateState {
        self.updater.install().unwrap();
        self.settled()
    }
}

fn available() -> UpdateState {
    UpdateState::Available {
        version: "0.2.0".to_owned(),
    }
}

fn failed(problem: UpdateProblem) -> UpdateState {
    UpdateState::Failed {
        version: Some("0.2.0".to_owned()),
        problem,
    }
}

#[test]
fn the_installer_is_kept_for_the_app_to_start() {
    let bench = Bench::new("windows", |_| UpdateTarget::WindowsInstaller);
    assert_eq!(bench.updater.status().state, UpdateState::Unknown);
    bench.publish(NEW, NEW);
    assert_eq!(bench.check(), available());
    assert!(!bench.dir.join("updates").exists(), "only when asked");

    assert_eq!(
        bench.install(),
        UpdateState::Restarting {
            version: "0.2.0".to_owned()
        }
    );
    let ready = bench.updater.ready().unwrap();
    assert_eq!(ready.arguments, ["/S", "/UPDATE"]);
    assert_eq!(
        ready.program,
        bench
            .dir
            .join("updates")
            .join("cabpilot-0.2.0-windows-x86_64-setup.exe")
    );
    assert_eq!(fs::read(&ready.program).unwrap(), NEW);
    assert_eq!(fs::read_dir(bench.dir.join("updates")).unwrap().count(), 1);

    // Nothing may take the file away between here and the start of it.
    bench.updater.check();
    assert_eq!(
        bench.updater.install(),
        Err(CommandError::UpdateUnavailable)
    );
    assert!(ready.program.exists());
}

#[test]
fn an_appimage_is_replaced_where_it_is() {
    let bench = Bench::new("appimage", |dir| {
        let image = dir.join("My CabPilot.AppImage");
        fs::write(&image, "the old version").unwrap();
        UpdateTarget::AppImage(image)
    });
    let image = bench.dir.join("My CabPilot.AppImage");
    bench.publish(NEW, NEW);
    assert_eq!(bench.check(), available());
    assert_eq!(fs::read(&image).unwrap(), b"the old version");

    assert!(matches!(bench.install(), UpdateState::Restarting { .. }));
    assert_eq!(fs::read(&image).unwrap(), NEW);
    let ready = bench.updater.ready().unwrap();
    assert_eq!(ready.program, fs::canonicalize(&image).unwrap());
    assert!(ready.arguments.is_empty());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = fs::metadata(&image).unwrap().permissions().mode();
        assert_ne!(mode & 0o100, 0, "it can be started");
    }
}

#[test]
fn a_file_that_is_not_the_one_told_of_changes_nothing() {
    for (label, served) in [
        ("other", b"the bad version".as_slice()),
        ("short", b"the new"),
    ] {
        let bench = Bench::new(label, |dir| {
            let image = dir.join("CabPilot.AppImage");
            fs::write(&image, "the old version").unwrap();
            UpdateTarget::AppImage(image)
        });
        bench.publish(NEW, served);
        bench.check();
        assert_eq!(bench.install(), failed(UpdateProblem::Damaged));
        assert_eq!(bench.updater.ready(), None);
        let left: Vec<_> = fs::read_dir(&bench.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(left, ["CabPilot.AppImage"], "{label}");
        assert_eq!(
            fs::read(bench.dir.join("CabPilot.AppImage")).unwrap(),
            b"the old version"
        );

        // It can be tried again.
        bench.publish(NEW, NEW);
        assert!(matches!(bench.install(), UpdateState::Restarting { .. }));
    }
}

#[test]
fn more_than_was_told_of_is_refused() {
    let bench = Bench::new("long", |_| UpdateTarget::WindowsInstaller);
    bench.publish(NEW, b"the new version, and more");
    bench.check();
    assert_eq!(bench.install(), failed(UpdateProblem::Unreadable));
}

#[test]
fn a_folder_that_cannot_be_written_is_named() {
    let bench = Bench::new("folder", |_| UpdateTarget::WindowsInstaller);
    bench.publish(NEW, NEW);
    bench.check();
    // A file where the folder should be.
    fs::write(bench.dir.join("updates"), "").unwrap();
    let UpdateState::Failed {
        problem: UpdateProblem::NotWritten { folder, .. },
        ..
    } = bench.install()
    else {
        panic!("{:?}", bench.updater.status());
    };
    assert_eq!(folder, bench.dir.join("updates"));
}

#[test]
fn offline_is_said_once_and_never_hides_a_version_already_found() {
    let bench = Bench::new("offline", |_| UpdateTarget::WindowsInstaller);
    assert!(matches!(
        bench.check(),
        UpdateState::Failed {
            version: None,
            problem: UpdateProblem::Unreachable { .. }
        }
    ));
    assert_eq!(
        bench.updater.install(),
        Err(CommandError::UpdateUnavailable)
    );
    bench.publish(NEW, NEW);
    assert_eq!(bench.check(), available());
    bench.shelf.lock().unwrap().clear();
    assert_eq!(bench.check(), available());
}

#[test]
fn it_looks_by_itself_only_while_the_switch_is_on_and_not_again_the_same_day() {
    let bench = Bench::new("switch", |_| UpdateTarget::WindowsInstaller);
    bench.publish(NEW, NEW);
    assert!(bench.updater.status().automatic, "on unless switched off");
    bench.updater.set_automatic(false).unwrap();
    bench.updater.check_if_due();
    assert_eq!(bench.settled(), UpdateState::Unknown);

    // Switching it on looks at once.
    bench.updater.set_automatic(true).unwrap();
    assert_eq!(bench.settled(), available());

    bench.shelf.lock().unwrap().clear();
    bench.updater.inner().offer = None;
    bench.updater.check_if_due();
    assert_eq!(bench.settled(), available(), "asked again too soon");
}

/// The whole way with the real latest release, about 40 MB. Run with `--ignored`; it needs the Internet.
#[test]
#[ignore = "needs the Internet"]
fn the_real_release_takes_the_place_of_an_old_appimage() {
    let dir = std::env::temp_dir().join(format!("cabpilot-update-real-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let image = dir.join("old.AppImage");
    fs::write(&image, "old").unwrap();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let updater = Updater::new(
        UpdateTarget::AppImage(image.clone()),
        "0.0.1",
        &dir,
        Box::new(GitHub::new(runtime.handle().clone())),
        runtime.handle().clone(),
    )
    .unwrap();
    let offer = updater.look().unwrap().expect("a release newer than 0.0.1");
    let made = updater.fetch(&offer);
    let size = fs::metadata(&image).unwrap().len();
    fs::remove_dir_all(&dir).unwrap();
    assert!(made.unwrap().arguments.is_empty());
    assert_eq!(size, offer.size);
}
