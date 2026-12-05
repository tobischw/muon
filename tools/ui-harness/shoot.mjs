// Screenshots the harness in light and dark mode with headless Chrome:
//   node tools/ui-harness/shoot.mjs <out-dir> [name-prefix] [extra query, e.g. select=t-landing]
// PAGE picks another page (e.g. PAGE=thread.html); WINDOW sets the window size (default 940,1040).
// Chrome is found the way the engine's screenshot tool finds it (crates/muon-core/src/tools/screenshot.rs).
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { existsSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { createServer } from "vite";

const BROWSERS = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
];

const [outDir = "ui-harness-shots", prefix = "threads", query = ""] = process.argv.slice(2);
const chrome = process.env.CHROME ?? BROWSERS.find((path) => existsSync(path));
if (!chrome) throw new Error("No Chromium-based browser found; set CHROME to one.");
mkdirSync(outDir, { recursive: true });

const server = await createServer({ configFile: fileURLToPath(new URL("./vite.config.ts", import.meta.url)), logLevel: "error" });
await server.listen();
const base = server.resolvedUrls.local[0];
// Its own profile, so a Chrome that is already open doesn't take the request over.
const profile = mkdtempSync(join(tmpdir(), "muon-ui-harness-"));
try {
  for (const theme of ["light", "dark"]) {
    const file = resolve(join(outDir, `${prefix}-${theme}.png`));
    // Async: the Vite server serving the page runs in this same process.
    await promisify(execFile)(chrome, [
      "--headless=new",
      `--user-data-dir=${profile}`,
      "--disable-gpu",
      "--hide-scrollbars",
      "--force-device-scale-factor=2",
      `--window-size=${process.env.WINDOW ?? "940,1040"}`,
      "--virtual-time-budget=4000",
      `--screenshot=${file}`,
      `${base}${process.env.PAGE ?? ""}?theme=${theme}${query ? `&${query}` : ""}`,
    ], { timeout: 60_000 });
    console.log(file);
  }
} finally {
  await server.close();
  rmSync(profile, { recursive: true, force: true });
}
