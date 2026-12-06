# The browser panel

The browser panel is a real browser tab inside the dock, so you can try what an agent built next to the thread that built it.

## Using it

| Keys | Does |
|---|---|
| ⌘L | Focus the address bar |
| ⌘R | Reload |
| ⌘[ and ⌘] | Back and forward |

Type an address or a search into **Search or enter address**. **Open in your browser** opens the page in your default browser. Open more tabs with ⌘K → **New browser tab**.

## Where links open

Links in threads, widgets and running servers open in the browser panel. To open them in your own browser instead, set **Settings → Browser → Open links in** to **Your browser**. ⌘-click a link to open it in your browser either way.

## Agents' screenshots

Agents don't drive the browser panel. When they check their work visually, they use a separate headless Chrome, Chromium, Brave or Edge in the background, and save the screenshots as [artifacts](/docs/concepts/artifacts). Turn that off with **Settings → Agents + Models → Visual progress**.
