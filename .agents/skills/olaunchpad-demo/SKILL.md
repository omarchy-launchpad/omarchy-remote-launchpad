---
name: olaunchpad-demo
description: Record Omarchy Remote Launchpad on a clean macOS desktop using computer use, then save a looping GIF and embed it in the repository README. Use when asked to create or refresh the Launchpad demo.
---

# Record the Launchpad demo

Produce `launchpad-demo.gif` in the repository root and embed it once in `README.md`. Each run uses fresh footage from the real app.

1. Read `README.md` and check the working tree. Follow the [capture and encoding instructions](references/capture.md) for the current checkout. Include the Launchpad menu bar item, launcher, and remote app windows in the capture area.
2. Use a running demo guest. Pick two installed apps that open cleanly in separate macOS windows. Open the Launchpad menu and choose **Show Launchpad…**. Search for the first app and press Return to open it. Pause on its window, reopen Launchpad, search for the second app, and open it beside the first. Hold both windows in view. Include **Manage Machines** and **Refresh** when they fit in a short take. On a demo VM, **Install apps…** can show how to reach Omarchy Terminal. Record actual package installation or VM setup when requested, using a disposable guest.
3. Aim for 15–25 seconds. Confirm both apps launched and the final two-window view is visible. Adjust framing or trim further if needed to keep text readable and the file near or below the size of the existing demo.
4. Replace `launchpad-demo.gif` after the candidate passes review. Reuse the existing README image embed and update its alt text if the new footage calls for it. If the embed is absent, add `![Omarchy Remote Launchpad searching for and opening Linux apps on macOS](launchpad-demo.gif)` under `## Goal`, or below the intro if that section has moved. Check that exactly one demo embed resolves to the repository-root GIF and that the diff preserves unrelated README edits.
5. Remove this run's raw takes. Report the GIF path, recorded actions, and any omitted flow. Leave committing and pushing to a separate request.
