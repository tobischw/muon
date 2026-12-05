# Themes

Muon's own light and dark theme, five alternate color themes, and the Muon Light and Muon Dark editor themes.

`muon.themes/muon` is the default **color theme**. Pick another one with the `appearance.colorTheme` setting:

| Theme | Look |
| --- | --- |
| Graphite | cool gray with a slight blue tint |
| Sepia | warm paper and warm charcoal |
| Midnight | pale blue-gray, and deep navy in dark mode |
| Forest | gray with a slight green tint |
| High Contrast | black on white and white on lifted black, with stronger borders and status colors |

The `appearance.theme` setting (system, light or dark) picks which variant shows. Each alternate theme also sets the editor palette, so code views use the same background and grays.

The editor themes are Monaco theme files in `editor/`. With the `editor.theme` setting on Auto, the editor uses Muon Light or Muon Dark to match the app; pick either one to use it in both modes.

With this extension turned off, Muon shows the same interface colors from the copy built into the app for the moment before extensions load, and the editor falls back to Monaco's plain light and dark themes.
