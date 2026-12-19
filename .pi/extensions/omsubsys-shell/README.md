# omsubsys-shell

Project-local Pi extension for running and testing Omarchy Subsystem in development.

It starts `make dev` only on demand via `/omsubsys start`, `/omsubsys show`, or the `omsubsys_shell` tool, then owns that watcher until the session shuts down. Do not start a second watcher.

## Interactive command

Run `/omsubsys` to open the floating omsubsys Control Center, or use:

- `/omsubsys status`
- `/omsubsys show`
- `/omsubsys launch Chromium`
- `/omsubsys logs`
- `/omsubsys errors`
- `/omsubsys restart`
- `/omsubsys stop`
- `/omsubsys start`
- `/omsubsys troubleshoot`

`logs`, `errors`, `status`, and `troubleshoot` open in a scrollable overlay. Use arrow keys or `Ctrl+U`/`Ctrl+D` to scroll and Escape to close. Launch automation uses macOS System Events; the terminal running Pi may need Accessibility permission.

## Agent tool

The extension registers `omsubsys_shell` with the same actions. The agent can manage the one hosted `make dev` process, launch applications by name or desktop ID, inspect current captured output, compare it with the append-only `errors.txt`, and restart after changes.

Tool calls render as compact, action-aware status rows. Multiline output stays collapsed by default and can be opened with Pi's tool-expand key.

The complete captured watcher output is stored in a project-specific temporary file under `$TMPDIR`; `status` reports its path.
