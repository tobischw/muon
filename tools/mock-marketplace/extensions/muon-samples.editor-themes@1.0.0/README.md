# Editor themes

Three themes for the code editor and diffs, one per way of writing them:

- **Linen** (light) and **Ember** (dark) are in Monaco's own theme format: `base`, `inherit`, `rules` with Monaco token names, and `colors`. What you write is what you get.
- **Tide** (dark) is a VS Code color theme, comments and all. Muon keeps its editor colors and maps its TextMate token colors onto Monaco's tokens. Some detail is lost: Monaco can't tell function names or properties apart from other identifiers in most languages.

Editor themes only change the editor. The rest of Muon keeps its color theme.

## Try it

1. Install **Editor themes** from the Extensions tab.
2. Press ⌘K ⌘T, choose **Editor theme…**, and move through the list: each theme shows at once in any open file or diff.
3. Press Enter to keep one, or Escape to go back.

The setting is `editor.theme` in Settings → Editor. "Auto" follows the color theme again.

## Bring your own

Copy a VS Code theme's `.json` into `themes/` and add it to `contributes.editorThemes` with its `appearance`. Themes that `include` another file need the two merged first.
