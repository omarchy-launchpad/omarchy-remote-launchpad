# Capture and encode a Launchpad demo

## Prepare the desktop

1. Use the packaged app for the revision you intend to record. Run `make build` if needed and open `dist/omarchy-launchpad.app`. Verify the running build before recording. A second launch can activate an existing instance because Launchpad shares a per-user lock across builds. Use a dedicated demo login if another build or a development watcher is in use.
2. Use an empty macOS Space or a dedicated demo desktop with a plain background. Arrange the capture area to include the controls and windows needed for the flow. Keep unrelated windows, Dock items, notifications, desktop files, and account details out of frame. Use a demo VM or SSH guest with a public-safe display name and apps that open to blank content. For first-run footage, use a separate demo login with empty Launchpad state and a disposable VM. Launchpad stores its machine data and instance lock under `~/Library/Application Support/omarchy-launchpad` even when `OMARCHY_LAUNCHPAD_CONFIG` points elsewhere.
3. Initialize native macOS computer use. Confirm that it can operate the Launchpad menu, recording controls, and app windows. Check for `ffmpeg` and `ffprobe`. Create a private temporary directory for the movie and GIF. Check a short test clip for capture permission, legible text, and a clean frame. Resolve any system permission prompts before recording.

## Record the take

1. Rehearse the flow. Close the rehearsal windows and return to the starting desktop before the take. Use computer use to open macOS Screenshot with `Shift-Command-5`. Select **Record Selected Portion**, size the selection around the rehearsed area, and set the save location to the temporary directory.
2. Start recording and drive the flow through the visible UI with computer use. Pause on the result long enough to read it. Stop through the macOS menu bar or `Control-Command-Escape`. Confirm recording has stopped even if the take fails.
3. Trim setup, dead time, and recording controls. Retake if unrelated prompts, windows, or private details appear. Restore temporary desktop settings and close the demo windows when capture is complete.

## Encode and check the GIF

Convert the trimmed movie to a looping GIF in the temporary directory. Start at 12 fps and up to 1,280 pixels wide. Set `demo_movie` and `demo_gif` to the temporary input and output paths.

```sh
ffmpeg -hide_banner -i "$demo_movie" -an \
  -vf "fps=12,scale=w='min(1280,iw)':h=-1:flags=lanczos,split[frames][colors];[colors]palettegen[palette];[frames][palette]paletteuse=dither=bayer:bayer_scale=3" \
  -loop 0 "$demo_gif"
```

Check the GIF with `ffprobe` and play it through a full loop. Confirm that the relevant UI and outcome are readable, the opening and closing frames are clean, and all visible details are safe to share with the intended audience.
