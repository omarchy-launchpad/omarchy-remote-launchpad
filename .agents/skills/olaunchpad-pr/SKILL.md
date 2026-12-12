---
name: olaunchpad-pr
description: Record before-and-after GIFs of an Omarchy Remote Launchpad change with macOS computer use and attach them inline to the GitHub pull request for reviewers.
---

# Record a Launchpad change for a pull request

Show reviewers the smallest UI flow that demonstrates the change. Attach the GIFs to the existing PR and keep the recordings outside the repository.

## Pick the revisions and record

1. Resolve the PR from the supplied URL or number, or from the current branch if it has a single matching open PR. Read its description and diff to pick the flow. Record the PR head SHA for **After** and its merge base with the PR base SHA for **Before**, unless the user names a different baseline. Fetch missing refs if needed. If there is no matching PR, ask for the target before uploading.
2. Build each revision in its own temporary detached worktree. For a checkout that expects `../x11-bridge`, provide a sibling checkout at the revision required by that build. Consult `.github/x11-bridge-rev` where present. Use a dedicated demo login or quit only the demo instance between builds. Confirm the intended executable is running before each take. If the PR changes the bridge agent or guest state, use the corresponding agent and equivalent disposable guest state for each build.
3. Follow the shared [capture and encoding instructions](../olaunchpad-demo/references/capture.md). Use the same starting state, capture region, input, and window layout for both takes. Hold the point where behavior diverges. Show the old behavior even if it is the bug. If the baseline lacks the feature, show where the same task stops. If the baseline cannot run, label the available recording **After** and state what prevented recording **Before**.
4. Save `launchpad-before.gif` and `launchpad-after.gif` outside the worktrees. Keep each GIF under GitHub's attachment limit of 10 MB. Trim waits and, if needed, lower the frame rate or dimensions while keeping both takes readable at the same scale. Review playback before uploading.

## Attach and verify

1. Use one `## Launchpad demo` section bounded by `<!-- olaunchpad-pr:start -->` and `<!-- olaunchpad-pr:end -->`. Label each GIF **Before** or **After** with its short commit SHA and describe the visible difference in one sentence. Use descriptive image alt text and stack the GIFs so reviewers can read them at full width.
2. Recheck the PR revisions and read the latest description before editing. If the head or merge base changed, recapture the affected take. Put the section in the description by default. If the description is read-only, use a PR comment if permitted. On reruns, update the existing marked section in the description or in your own comment and preserve surrounding text.
3. For the description, prefer GitHub CLI when `gh pr edit --help` lists `--attach`. Write the updated description to a temporary Markdown file with image references matching the local GIF paths. Use `gh pr edit "$pr_url" --body-file "$pr_body_file" --attach "$before_gif" --attach "$after_gif"`, passing only the attachments that exist. GitHub CLI rewrites the local references to uploaded URLs. If CLI attachment is unavailable, or when updating a comment, use the web editor's **Attach files** control. Place the generated image markup in the marked section and save. See [GitHub CLI attachments](https://docs.github.com/en/github-cli/github-cli/attaching-files-with-github-cli) and [browser attachments](https://docs.github.com/en/get-started/writing-on-github/working-with-advanced-formatting/attaching-files).
4. Reload the PR and confirm the intended section appears once and each uploaded GIF plays inline under its label. Report the PR link and recorded revisions. Remove only the worktrees and raw takes created for this run. If upload or verification is blocked, retain the reviewed GIFs in the temporary directory and report their paths and the blocker.
