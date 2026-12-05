//! Client for the Try Omarchy run-mode protocol.
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader, Read, Write},
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread,
};

#[path = "vm_run/provision.rs"]
mod provision;
pub use provision::{PreparedVm, prepare_vm, wait_for_desktop};

const FACTORY_DIRECTORY: &str = "shell-factory";

fn factory_manifest(helper: &Path) -> io::Result<(PathBuf, String, u64)> {
    let guest = helper
        .parent()
        .expect("runtime helper has a parent")
        .join("../Resources/guest");
    let manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(guest.join("factory.json"))?)?;
    let digest = manifest["disk"]["sha256"]
        .as_str()
        .filter(|digest| is_digest(digest))
        .ok_or_else(|| io::Error::other("Invalid factory image digest"))?;
    let bytes = manifest["disk"]["bytes"]
        .as_u64()
        .filter(|&bytes| bytes > 0)
        .ok_or_else(|| io::Error::other("Invalid factory image size"))?;
    Ok((guest, digest.to_owned(), bytes))
}

fn is_digest(digest: &str) -> bool {
    digest.len() == 64
        && digest
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// Try Omarchy 1.4.1 drops the factory cache environment override in run
/// mode, but its downloader and disk launcher both use this workspace path.
fn prepare_factory(helper: &Path, workspace: &Path) -> io::Result<Option<(File, bool)>> {
    let root = workspace.parent().expect("managed VM has a parent");
    let Some(lock) = crate::instance::acquire(&root.join(".factory.lock"))? else {
        return Ok(None);
    };
    let (_, digest, bytes) = factory_manifest(helper)?;
    let cache = root.join(FACTORY_DIRECTORY);
    fs::create_dir_all(&cache)?;
    let image = format!("{digest}.img");
    let cached_image = cache.join(&image);
    if !cached_image.exists() {
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            if !entry.file_type()?.is_dir()
                || name.len() != 32
                || !name.as_encoded_bytes().iter().all(u8::is_ascii_hexdigit)
            {
                continue;
            }
            let source = entry.path().join(FACTORY_DIRECTORY);
            if source
                .symlink_metadata()
                .is_ok_and(|metadata| metadata.is_dir())
            {
                let source = source.join(&image);
                if source
                    .symlink_metadata()
                    .is_ok_and(|metadata| metadata.is_file() && metadata.len() == bytes)
                {
                    fs::hard_link(source, &cached_image)?;
                    break;
                }
            }
        }
    }

    let cached = cached_image.is_file();
    let local = workspace.join(FACTORY_DIRECTORY);
    let legacy = workspace.join("shell-factory.legacy");
    let target = Path::new("..").join(FACTORY_DIRECTORY);
    match local.symlink_metadata() {
        Ok(metadata) if metadata.is_dir() => {
            // Keep the old cache intact and seed the shared download from it
            // when this VM was created before sharing was introduced.
            fs::rename(&local, &legacy)?;
        }
        Ok(_) if local.read_link().is_ok_and(|link| link == target) => {
            return Ok(Some((lock, cached)));
        }
        Ok(_) => return Err(io::Error::other("Invalid VM factory cache path")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    if !cached {
        for suffix in [".zst", ".zst.download"] {
            let name = format!("{image}{suffix}");
            let source = legacy.join(&name);
            let destination = cache.join(name);
            if !destination.exists()
                && source
                    .symlink_metadata()
                    .is_ok_and(|metadata| metadata.is_file())
            {
                fs::rename(source, destination)?;
            }
        }
    }
    symlink(target, local)?;
    Ok(Some((lock, cached)))
}

pub fn prepare_runtime(cache: PathBuf) -> Receiver<Result<PathBuf, String>> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = sender.send(install_runtime(&cache));
    });
    receiver
}

fn install_runtime(cache: &Path) -> Result<PathBuf, String> {
    let script = vm_script("install-vm-runtime")?;
    let output = Command::new("/bin/sh")
        .arg(script)
        .arg(cache)
        .output()
        .map_err(|error| format!("Could not prepare the Omarchy runtime. {error}"))?;
    if !output.status.success() {
        let errors = String::from_utf8_lossy(&output.stderr);
        return Err(errors
            .lines()
            .rev()
            .find(|line| !line.trim().is_empty())
            .unwrap_or("Could not prepare the Omarchy runtime.")
            .into());
    }
    let helper = PathBuf::from(
        String::from_utf8(output.stdout)
            .map_err(|_| "Invalid Omarchy runtime path.")?
            .trim_end_matches('\n'),
    );
    if !helper.is_file() {
        return Err("Could not find the cached Omarchy runtime.".into());
    }
    Ok(helper)
}

fn vm_script(name: &str) -> Result<PathBuf, String> {
    crate::remote::resource(name)
        .or_else(|| {
            std::env::current_exe()
                .ok()?
                .ancestors()
                .map(|p| p.join("scripts").join(name))
                .find(|p| p.is_file())
        })
        .ok_or_else(|| format!("Could not find the {name} script."))
}

fn runtime_command(path: &Path) -> Command {
    let mut command = Command::new(path);
    for (key, _) in std::env::vars_os() {
        if ["OMARCHY_", "TRYOMARCHY_", "SDL_"]
            .iter()
            .any(|prefix| key.as_encoded_bytes().starts_with(prefix.as_bytes()))
        {
            command.env_remove(key);
        }
    }
    command
}

pub struct VmRun {
    child: Child,
    // The helper treats EOF as a request to shut down the guest.
    _input: ChildStdin,
    events: Receiver<serde_json::Value>,
    message: String,
    failed: bool,
    factory_lock: Option<File>,
}

impl VmRun {
    /// Returns None while another VM is preparing the shared factory disk.
    pub fn try_start(
        helper: &Path,
        name: &str,
        storage: Option<&Path>,
    ) -> Result<Option<Self>, String> {
        let mut factory_lock = None;
        if let Some(workspace) = storage
            && !workspace.join("shell/disk.img").is_file()
        {
            let Some((lock, cached)) = prepare_factory(helper, workspace)
                .map_err(|error| format!("Could not prepare the Omarchy image cache. {error}"))?
            else {
                return Ok(None);
            };
            // The downloader unlocks before decompression. Keep another
            // fresh VM from racing the launcher's shared .img.partial file.
            factory_lock = (!cached).then_some(lock);
        }
        let product = if name.chars().count() <= 64 && name.len() <= 255 {
            name
        } else {
            "Omarchy"
        };
        let mut config = serde_json::json!({
            "version": 1,
            "productName": product,
            "bridges": ["clipboard", "battery", "timezone"],
            "network": "shared",
        });
        if let Some(path) = storage {
            config["storageRoot"] = path.to_str().ok_or("Invalid VM storage path.")?.into();
        }
        let mut line = serde_json::to_vec(&config).map_err(|e| e.to_string())?;
        line.push(b'\n');

        // Follow the upstream client. Inherited overrides can select another disk or network.
        let mut child = runtime_command(helper)
            .arg("--run-vm")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Could not start the Omarchy runtime. {e}"))?;
        let mut input = child.stdin.take().expect("piped VM input");
        if let Err(error) = input.write_all(&line) {
            drop(input);
            thread::spawn(move || {
                let _ = child.wait();
            });
            return Err(format!("Could not configure the Omarchy runtime. {error}"));
        }
        let mut stdout = BufReader::new(child.stdout.take().expect("piped VM output"));
        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            let mut line = Vec::new();
            while let Ok(size) = stdout.by_ref().take(16_385).read_until(b'\n', &mut line) {
                if size == 0 {
                    break;
                }
                if size <= 16_384
                    && let Ok(event) = serde_json::from_slice(&line)
                    && sender.send(event).is_err()
                {
                    break;
                }
                line.clear();
            }
        });
        Ok(Some(Self {
            child,
            _input: input,
            events,
            message: "Starting Omarchy…".into(),
            failed: false,
            factory_lock,
        }))
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn shutdown(mut self) -> Result<(), String> {
        drop(self._input);
        self.child
            .wait()
            .map_err(|error| format!("Could not stop the VM before removing its disk. {error}"))?;
        Ok(())
    }

    /// Returns whether the displayed status changed and whether the helper exited.
    pub fn poll(&mut self) -> (bool, bool) {
        let mut changed = false;
        loop {
            match self.events.try_recv() {
                Ok(event) => {
                    if event["version"].as_u64() != Some(1) {
                        continue;
                    }
                    let message = match event["event"].as_str() {
                        Some("error") => {
                            self.failed = true;
                            event["message"].as_str().map(str::to_owned)
                        }
                        Some("progress") if !self.failed => Some(progress(&event)),
                        Some("ready") if !self.failed => {
                            self.factory_lock = None;
                            Some("VM started.".into())
                        }
                        Some("stopping") if !self.failed => Some("Shutting down Omarchy…".into()),
                        _ => None,
                    };
                    if let Some(message) = message {
                        self.message = message;
                        changed = true;
                    }
                }
                Err(mpsc::TryRecvError::Empty) => return (changed, false),
                Err(mpsc::TryRecvError::Disconnected) => {
                    return match self.child.try_wait() {
                        Ok(None) => (changed, false),
                        Ok(Some(_)) | Err(_) if self.failed => (changed, true),
                        Ok(Some(status)) if status.success() => {
                            self.message = "VM stopped.".into();
                            (true, true)
                        }
                        _ => {
                            self.message =
                                "Omarchy stopped unexpectedly. Try opening the VM again.".into();
                            (true, true)
                        }
                    };
                }
            }
        }
    }
}

fn progress(event: &serde_json::Value) -> String {
    let phase = match event["phase"].as_str() {
        Some("waiting-for-download") => "Waiting for the Omarchy image",
        Some("downloading") => "Downloading the Omarchy image",
        Some("reconnecting") => "Reconnecting to resume the download",
        Some("paused") => "Download paused until an unmetered connection is available",
        Some("verifying-download" | "verifying") => "Verifying the Omarchy image",
        Some("preparing" | "finishing") => "Preparing the VM disk",
        _ => "Starting Omarchy",
    };
    match event["percent"].as_u64().filter(|percent| *percent <= 100) {
        Some(percent) => format!("{phase} ({percent}%)"),
        None => format!("{phase}…"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        os::unix::fs::PermissionsExt,
        time::{Duration, Instant},
    };

    #[test]
    fn shares_factory_images_by_digest_across_workspaces() {
        let root = std::env::temp_dir().join(format!(
            "launchpad-factory-cache-{}",
            crate::remote::token().unwrap()
        ));
        let helper = root.join("Runtime/Contents/MacOS/omarchy-vm-helper");
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        let manifest_dir = root.join("Runtime/Contents/Resources/guest");
        fs::create_dir_all(&manifest_dir).unwrap();
        let manifest = manifest_dir.join("factory.json");
        let set_digest = |digest: &str| {
            fs::write(
                &manifest,
                serde_json::json!({ "disk": { "sha256": digest, "bytes": 5 } }).to_string(),
            )
            .unwrap();
        };
        let digest = "a".repeat(64);
        set_digest(&digest);
        let image = format!("{digest}.img");
        let vm_root = root.join("VMs");
        let legacy = vm_root.join("1".repeat(32));
        let first = vm_root.join("2".repeat(32));
        let second = vm_root.join("3".repeat(32));
        let legacy_cache = legacy.join(FACTORY_DIRECTORY);
        fs::create_dir_all(&legacy_cache).unwrap();
        fs::write(legacy_cache.join(&image), b"image").unwrap();
        fs::create_dir(&first).unwrap();
        fs::create_dir(&second).unwrap();

        let (lock, cached) = prepare_factory(&helper, &first).unwrap().unwrap();
        assert!(cached);
        assert!(prepare_factory(&helper, &second).unwrap().is_none());
        drop(lock);
        fs::remove_dir_all(&legacy).unwrap();
        fs::remove_dir_all(&first).unwrap();
        assert!(prepare_factory(&helper, &second).unwrap().unwrap().1);
        let second_cache = second.join(FACTORY_DIRECTORY);
        assert_eq!(fs::read(second_cache.join(image)).unwrap(), b"image");

        let new_digest = "b".repeat(64);
        set_digest(&new_digest);
        let new_image = format!("{new_digest}.img");
        assert!(!prepare_factory(&helper, &second).unwrap().unwrap().1);
        assert!(!second_cache.join(&new_image).exists());
        fs::write(second_cache.join(&new_image), b"newer").unwrap();
        assert_eq!(
            fs::read(vm_root.join(FACTORY_DIRECTORY).join(new_image)).unwrap(),
            b"newer"
        );
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn starts_run_mode_for_the_selected_disk_and_keeps_its_input_open() {
        let root = std::env::temp_dir().join(format!(
            "launchpad-run-mode-{}",
            crate::remote::token().unwrap()
        ));
        fs::create_dir(&root).unwrap();
        let helper = root.join("omarchy-vm-helper");
        fs::write(
            &helper,
            r#"#!/bin/sh
set -eu
test "$1" = "--run-vm"
IFS= read -r config
printf '%s' "$config" > "$(dirname "$0")/config.json"
printf '%s\n' '{"version":1,"event":"progress","phase":"downloading","percent":45}'
printf '%s\n' '{"version":1,"event":"ready"}'
if IFS= read -r request; then exit 1; fi
touch "$(dirname "$0")/shutdown"
"#,
        )
        .unwrap();
        fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();

        let workspace = root.join("Development guest");
        fs::create_dir_all(workspace.join("shell")).unwrap();
        fs::write(workspace.join("shell/disk.img"), b"existing disk").unwrap();
        let mut run = VmRun::try_start(&helper, "Development", Some(&workspace))
            .unwrap()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !run.message().starts_with("VM started.") {
            let (_, exited) = run.poll();
            assert!(
                !exited,
                "VM exited before reaching ready: {}",
                run.message()
            );
            assert!(Instant::now() < deadline, "VM readiness timed out");
            thread::sleep(Duration::from_millis(10));
        }
        let config: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("config.json")).unwrap()).unwrap();
        assert_eq!(config["version"], 1);
        assert_eq!(config["productName"], "Development");
        assert_eq!(config["storageRoot"], workspace.to_str().unwrap());
        assert_eq!(config["network"], "shared");

        let shutdown = root.join("shutdown");
        assert!(!shutdown.exists());
        run.shutdown().unwrap();
        assert!(shutdown.is_file());
        fs::remove_dir_all(root).unwrap();
    }
}
