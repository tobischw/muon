# Install and update

Muon comes as a disk image for Macs with Apple silicon. It updates itself after that.

## Download

1. Download the latest `.dmg` from the [releases page](https://github.com/tobischw/muon/releases/latest). It's named `Muon_<version>_aarch64.dmg`.
2. Open it and drag **Muon** to **Applications**.
3. Eject the disk image.

## Open it the first time

Muon isn't notarized by Apple yet; it's signed ad hoc. macOS blocks the first launch, and you allow it once:

1. Open **Muon** from Applications. macOS says it can't check the app. Click **Done**.
2. Open **System Settings → Privacy & Security** and scroll down to **Security**.
3. Next to "Muon was blocked to protect your Mac", click **Open Anyway**, and confirm with your password or Touch ID.
4. Click **Open** in the dialog that follows.

From then on Muon opens like any other app. On macOS 14 and earlier you can instead right-click Muon in Applications and choose **Open**.

> If you prefer Terminal, removing the quarantine flag has the same effect:
>
> ```sh
> xattr -dr com.apple.quarantine /Applications/Muon.app
> ```

## Updates

Muon checks for a new version at launch and every few hours, and downloads it in the background. Each update is signed, and Muon checks the signature before installing it.

- When an update is ready, the title bar shows **Update**. Choose **Restart to update**, or **Later**. While agents are working, the button reads **Restart anyway**, since restarting stops them.
- To check by hand, use **Muon → Check for Updates…** or **Settings → Updates → Check now**.
- To stop automatic checks, turn off **Settings → Updates → Check for updates automatically**.

Threads survive the restart. A turn that was cut off says so and offers **Resume**.

## Where Muon keeps things

Everything lives in `~/.muon`:

| Path | What's there |
|---|---|
| `settings.json` | Your settings. Everything in Settings is saved here. |
| `config.json` | API keys and tokens, readable only by you (mode 0600). Never in `settings.json`. |
| `threads/` | Each thread's event log and artifacts. |
| `worktrees/` | The working folders of threads' branches. |
| `projects/` | Per-project context documents and private memory. |
| `providers/`, `agents/`, `extensions/` | Your own providers, external agents and installed extensions. |

## Uninstall

Quit Muon, move it from Applications to the Trash, and delete `~/.muon` if you want your threads and settings gone too. Branches Muon created in your repositories stay; they all start with `muon/`.
