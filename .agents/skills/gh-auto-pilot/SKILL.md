---
name: gh-auto-pilot
description: Take one Ready issue from the 0.1 project board, move it to In flight, implement it, open a PR, and move it to PR Ready.
disable-model-invocation: true
---

# GH Auto Pilot

Treat invocation as authorization to move one board card, push one branch, and open one PR. Proceed without a confirmation prompt. Handle one issue per invocation. Never merge the PR and never close the issue. Scott reviews and merges, and the merge closes the issue.

The board is the GitHub project titled `0.1` owned by the `omarchy-launchpad` org. Its Status column moves `Ready` -> `In flight` -> `PR Ready`.

1. Resolve the board. Run `gh project list --owner omarchy-launchpad --format json` and take the project titled `0.1`. Keep its `number` and `id`. If `gh` reports a missing `project` scope, stop and ask Scott to run `gh auth refresh -s project`.
2. Resolve the Status field. Run `gh project field-list <number> --owner omarchy-launchpad --format json` and keep the Status field id plus the option ids for `In flight` and `PR Ready`. Match option names case-insensitively. Stop and report the options you found if either is missing.
3. Pick the issue. Run `gh project item-list <number> --owner omarchy-launchpad --format json --limit 200`. Keep items whose status is exactly `Ready`, whose content type is `Issue`, and whose repository is this one. Take the first, which is the top of the column. Ignore every other status, including Backlog and In flight. If nothing is Ready, say so and stop.
4. Move the card to In flight before touching code, so nobody else takes it:
   `gh project item-edit --project-id <project id> --id <item id> --field-id <status field id> --single-select-option-id <in flight option id>`
5. Read the issue with `gh issue view <n> --comments`. If it is too vague to implement or needs a decision only Scott can make, comment on the issue with the question, leave the card In flight, report, and stop.
6. Fetch `origin main` and create a worktree so the main checkout stays untouched:
   `git worktree add .claude/worktrees/issue-<n>-<slug> -b issue-<n>-<slug> origin/main`
   Do all work there.
7. Implement the issue and nothing beyond it. Add or update tests for the behavior you change.
8. Run the repository's formatting, static checks, and tests. Fix failures your change caused and rerun until green. If you cannot get them green, leave the card In flight, report the failure output, and stop without opening a PR.
9. Commit in the repository's existing message style and push the branch with `git push -u origin HEAD`. Never push to `main`.
10. Open the PR with `gh pr create --base main`. The body must contain `Closes #<n>` so the merge closes the issue, followed by a short account of what changed and how you validated it.
11. Move the card to PR Ready with the same `gh project item-edit` command and the `PR Ready` option id.
12. Report the issue number, the PR URL, the validation you ran, and anything you skipped.
