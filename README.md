# Omarchy Remote Launchpad

Work with an Omarchy virtual machine or remote machine seamlessly from your Mac (broader support TBC)

![Omarchy Remote Launchpad with a remote ChatGPT window on macOS](screenshot.png)

## Goal

The main goal for this project is to meld an Omarchy machine with your current host. This means using applications installed on Omarchy as if it were native to MacOS or Windows

I want to create the ability to use remote machines and VMs in a way that is indistinguishable from your native applications, allowing you to get the best of both worlds with as little friction as possible

![Demo of Omarchy Remote Launchpad opening Linux apps in native macOS windows](launchpad-demo.gif)

## Limitations

Currently the only supported *client* is OSX with 2 modes of running

- Remote: A preconfigured SSH enabled Omarchy instance (and sufficient access)
- Virtual Machine: An Omarchy instance running locally on your Mac

## Install

Download the `.dmg` from [Releases](https://github.com/omarchy-launchpad/omarchy-remote-launchpad/releases), open it and drag `omarchy-launchpad.app` to Applications. Stable releases are tagged `v*`. The `nightly` and `bleeding-edge` releases track `main`.

## Getting started

Start Docker Desktop, then choose **Set up Omarchy** on first launch. If you already have a saved machine, choose **Create VM** in **Manage Machines**. Keep the suggested settings and choose **Create and start VM**. Launchpad prepares the disk, starts Omarchy in the background, installs the bridge agent, and loads your apps without a guest sign-in on first boot. Use **Start VM** to boot a saved virtual machine in the background.

X11 and Xwayland apps open in individual macOS windows. Launchpad gives Google Chrome and Omarchy web apps that use Chrome separate X11 profiles. Omarchy Terminal opens the guest shell in macOS Terminal over SSH. Apps that require native Wayland still need Wayland window streaming.

On a connected VM, choose **Install apps…** to open Omarchy Terminal. After installing an app with a desktop launcher, return to Launchpad and choose **Refresh**.

You can supply a guest password for later sign-ins and `sudo`. If you leave it blank, Launchpad generates one and saves it in the owner-only file `~/Library/Application Support/omarchy-launchpad/VMs/<workspace-id>/shell/guest-password`.

In **Manage Machines**, **Remove** stops the selected VM and deletes its disk files. If that VM was active, it also clears the current selection.

## Build from source

You need Rust (stable, via [rustup](https://rustup.rs)) and the Xcode command line tools.

```sh
git clone https://github.com/omarchy-launchpad/omarchy-remote-launchpad.git
cd omarchy-remote-launchpad
make run     # build dist/omarchy-launchpad.app and open it
make check   # rustfmt and clippy
make test
```

A source build does not bundle the Linux bridge agent. To build the agent, or to run `make dev` and `scripts/test-native`, clone [x11-bridge](https://github.com/omarchy-launchpad/x11-bridge) next to this repository as `../x11-bridge`. `Cargo.toml` pins `x11-bridge-protocol` to a git revision, so to build against your local protocol changes add this to `.cargo/config.toml`:

```toml
[patch."https://github.com/omarchy-launchpad/x11-bridge.git"]
x11-bridge-protocol = { path = "../x11-bridge/crates/protocol" }
```

The override changes `Cargo.lock`, so the `--locked` targets (`make check`, `make test`, `make build`) fail until you remove it.

## On the Horizon

- Windows Support
- File Shares
- Audio / Video streaming
- Broader Window Manager (Wayland)

## Development

On macOS with Rust stable, Xcode Command Line Tools and Python 3, run
`./scripts/agent-setup`, then `make test-fast` and `make test-ui`.
Try `./scripts/agent-ui catalogue` for a disposable Launchpad Lab with
simulated apps, or `./scripts/agent-ui fresh` for first run.
See [agent development guide](AGENTS.md) for computer-use tasks, fixture
controls and real SSH/X11 tests.

## Guest server preview

Release builds bundle a pinned Linux guest server for ARM64 and x86-64. The
preview is opt-in. Create an empty guest-server marker beside the active target
file, then restart Launchpad. For the default profile:

```sh
touch "$HOME/Library/Application Support/omarchy-launchpad/omarchy-launchpad.guest-server"
```

Use **Install Agent** for SSH machines. For a managed VM, connect and select
**Retry agent setup** if Launchpad reports the server is missing. Launchpad checks the bundled server checksum on the guest and installs it at a versioned
path under the SSH user's `~/.local/bin`. The control connection uses the
existing SSH login. The viewer still uses x11-bridge for frames and input.

**Window → Close Remote Window** asks the guest app to close its window. The
ordinary close button detaches the viewer. Preview mode opens the first window
identified by the server for a launch. After an interrupted stream, the viewer
tries the existing handle. After a server restart it asks the bridge to find
or reopen the app and resolves its new handle.

Remove the marker and reopen Launchpad and its remote viewers to return to the
direct bridge path. Installed versioned server binaries can stay on the guest.
