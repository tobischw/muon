# Installing extensions

Open **Extensions** with ⌘⇧X, or the puzzle icon at the foot of the activity bar. It has three lists: **Installed**, **Marketplace** and **Updates**.

## From a marketplace

A marketplace is a site that lists extensions. Muon doesn't come with one set up yet. To add one, open the **More** menu (…) → **Manage sources…** and enter its address, like `https://example.com/marketplace`.

Then search under **Marketplace**, open an extension, and click **Install**. A dialog says what it may do, in plain sentences, with every command it runs. Nothing is installed until you agree. Each download is checked against the marketplace's hash before it's unpacked.

## From a file or a folder

In the **More** menu:

- **Install from file…** takes a packed extension, a `.tgz`. The dialog shows its hash, since there's no marketplace to check it against.
- **Install from folder…** copies an extension folder in. It takes a Claude Code plugin folder too.
- **Link development folder…** uses a folder in place and reloads it whenever you save. See [Building an extension](/docs/extensions/building).

Installed extensions live in `~/.muon/extensions/`.

## Turning them on and off

Each extension's page has **Enable** or **Disable**, for all projects or just this one, and **Uninstall**. Changes apply to new threads; running threads keep their tools, so their prompt cache keeps working.

## Updates

Muon checks for extension updates at startup and once a day. They're listed under **Updates**, with **Update all**. With **Settings → Marketplace → Update automatically** on, updates that ask for nothing new install by themselves; an update that adds or changes a permission always asks first.

## When something's wrong

An extension with a problem shows `!` in the list and a **Problems** tab on its page. A broken extension never stops Muon from starting. Safe mode, from the shield button, runs only the built-in ones.

Some extensions need `uv` or Node. If they aren't installed, Muon downloads the official release into `~/.muon/runtimes` the first time it's needed (**Settings → Marketplace → Install runtimes automatically**).
