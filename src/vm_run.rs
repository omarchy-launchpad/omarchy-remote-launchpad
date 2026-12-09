//! Lifecycle of a headless Try Omarchy guest.
use crate::machine_store::VmSpecs;
use std::{
    fs::{self, File},
    io::{self, BufRead, BufReader},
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
    // Closing stdin tells the launcher to stop QEMU and its bridges.
    input: ChildStdin,
    events: Receiver<String>,
    message: String,
    ready: bool,
    failed: bool,
}

impl VmRun {
    pub fn start(
        helper: &Path,
        name: &str,
        storage: &Path,
        port: u16,
        specs: &VmSpecs,
        shared_folder: &Path,
    ) -> Result<Self, String> {
        // The runtime refuses a missing folder, so create it on first start.
        fs::create_dir_all(shared_folder)
            .map_err(|error| format!("Could not create the shared folder. {error}"))?;
        let scripts = helper
            .parent()
            .expect("runtime helper has a parent")
            .join("../Resources/scripts");
        let mut child = runtime_command(Path::new("/bin/bash"))
            .args([
                "-c",
                include_str!("vm_run/run-headless.sh"),
                "run-headless-vm",
            ])
            .arg(scripts)
            .env("OMARCHY_PRODUCT_NAME", name)
            .env("OMARCHY_QEMU_GPU_STATE_ROOT", storage)
            .env("OMARCHY_QEMU_GPU_PORT_FORWARDS", format!("tcp:{port}:22"))
            .env("OMARCHY_QEMU_GPU_IMMERSIVE", "0")
            .env("OMARCHY_QEMU_GPU_BRIDGES", "clipboard battery timezone")
            .env("OMARCHY_QEMU_GPU_SHARED_FOLDER", shared_folder)
            .envs(specs.environment())
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("Could not start the Omarchy runtime. {error}"))?;
        let input = child.stdin.take().expect("piped VM input");
        let stderr = child.stderr.take().expect("piped VM errors");
        let (sender, events) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stderr).lines().map_while(Result::ok) {
                eprintln!("{line}");
                if (line.starts_with("[qemu-gpu] Ready.") || line.starts_with("run-qemu-gpu: "))
                    && sender.send(line).is_err()
                {
                    break;
                }
            }
        });

        Ok(Self {
            child,
            input,
            events,
            message: "Starting Omarchy…".into(),
            ready: false,
            failed: false,
        })
    }

    pub fn message(&self) -> &str {
        &self.message
    }

    pub fn is_ready(&self) -> bool {
        self.ready && !self.failed
    }

    pub fn shutdown(mut self) -> Result<(), String> {
        drop(self.input);
        let status = self
            .child
            .wait()
            .map_err(|error| format!("Could not stop the VM before removing its disk. {error}"))?;
        if !status.success() {
            return Err(format!(
                "Could not stop the VM before removing its disk. {status}"
            ));
        }
        Ok(())
    }

    /// Returns whether the displayed status changed and whether the launcher exited.
    pub fn poll(&mut self) -> (bool, bool) {
        let mut changed = false;
        loop {
            match self.events.try_recv() {
                Ok(line) => {
                    if let Some(error) = line.strip_prefix("run-qemu-gpu: ") {
                        self.failed = true;
                        self.message = error.to_owned();
                        changed = true;
                    } else if !self.failed {
                        self.ready = true;
                        self.message = "VM started.".into();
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
                                "Omarchy stopped unexpectedly. Try starting the VM again.".into();
                            (true, true)
                        }
                    };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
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
        // A parallel test can fork before close-on-exec takes effect.
        lock.unlock().unwrap();
        fs::remove_dir_all(&legacy).unwrap();
        fs::remove_dir_all(&first).unwrap();
        let (lock, cached) = prepare_factory(&helper, &second).unwrap().unwrap();
        assert!(cached);
        lock.unlock().unwrap();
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
    fn starts_headless_and_stops_when_launchpad_closes_the_pipe() {
        let root = std::env::temp_dir().join(format!(
            "launchpad-run-mode-{}",
            crate::remote::token().unwrap()
        ));
        let helper = root.join("Runtime/Contents/MacOS/omarchy-vm-helper");
        let scripts = root.join("Runtime/Contents/Resources/scripts");
        fs::create_dir_all(helper.parent().unwrap()).unwrap();
        fs::create_dir_all(&scripts).unwrap();
        fs::write(
            scripts.join("run-qemu-gpu.sh"),
            r#"#!/bin/bash
set -eu
script_dir=$(cd "$(dirname "$0")" && pwd -P)
[[ $script_dir == */Resources/scripts ]]
[[ $OMARCHY_PRODUCT_NAME == Development ]]
[[ $OMARCHY_QEMU_GPU_PORT_FORWARDS == tcp:32222:22 ]]
[[ -d $OMARCHY_QEMU_GPU_SHARED_FOLDER && $OMARCHY_QEMU_GPU_SHARED_FOLDER == */Shared ]]
args=(
  -device "virtio-gpu-gl-pci,id=omarchy-gpu,max_outputs=1"
  -display "cocoa,gl=on,show-cursor=on,zoom-to-fit=on,full-screen=$full_screen,full-grab=on,immersive=$immersive,swap-opt-cmd=off"
)
[[ "${args[*]}" == "-device virtio-gpu-pci,id=omarchy-gpu,max_outputs=1 -display none" ]]
cd "$OMARCHY_QEMU_GPU_STATE_ROOT"
trap 'touch shutdown; exit 0' TERM
echo "[qemu-gpu] Ready. QMP: test" >&2
while :; do sleep 0.1; done
"#,
        )
        .unwrap();

        let workspace = root.join("Development guest");
        fs::create_dir(&workspace).unwrap();
        let mut run = VmRun::start(
            &helper,
            "Development",
            &workspace,
            32222,
            &VmSpecs::default(),
            &root.join("Shared"),
        )
        .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while run.message() != "VM started." {
            let (_, exited) = run.poll();
            assert!(
                !exited,
                "VM exited before reaching ready: {}",
                run.message()
            );
            assert!(Instant::now() < deadline, "VM readiness timed out");
            thread::sleep(Duration::from_millis(10));
        }
        assert!(!workspace.join("shutdown").exists());
        run.shutdown().unwrap();
        assert!(workspace.join("shutdown").is_file());
        fs::remove_dir_all(root).unwrap();
    }
}
