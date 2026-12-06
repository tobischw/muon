# Checkpoints and forks

Every turn ends with a checkpoint: a snapshot of the thread's worktree. You can see what changed in any turn, and fork from it to try something else.

![A diff in the code editor beside a thread's transcript, with a checkpoint divider](shot:diff "A checkpoint's changes, opened beside the transcript.")

## Checkpoints

When a turn ends, Muon saves the worktree as a commit under `refs/muon/<thread>/<turn>`. It's not on any branch, so it doesn't clutter your history.

In the transcript, each turn ends with a divider, **Checkpoint 3**, with two buttons:

- **Changes** shows what that turn changed.
- **Fork** starts a new thread from that point.

Checkpoints need git. Turn them off with **Settings → Threads → Checkpoints**, though forking needs them.

## Forks

A fork is a new thread that starts from a checkpoint: it gets the conversation up to that turn, and a new branch whose files are as they were at that checkpoint. The original thread carries on unchanged.

Ways to fork:

- **Fork** on a checkpoint divider.
- **Branch from here** on one of your messages, which forks from the turn before it, so you can ask differently.
- **Fork from latest checkpoint** in the thread's menu.

Use a fork to try a second approach side by side, or to go back: there's no "undo turn", so to drop the last turns, fork from the checkpoint before them and continue there.
