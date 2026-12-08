// Regenerates the site's brand images in site/public, all from the app icon's art: the favicons, and
// the social cards a pasted link shows. Chrome sets the cards' text in Inter; it's found the way
// tools/ui-harness/shoot.mjs finds it, or set CHROME to one.
// Usage: pnpm brand:site
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { CARD_SIZE, CARDS } from "../../site/src/seo.ts";
import { encodeIco } from "./ico.ts";
import { renderIcon, ROUNDED_FRAME, SQUARE_FRAME } from "./icon.ts";
import { cardHtml, renderCardArt } from "./og.ts";
import { encodePng } from "./png.ts";

const PUBLIC = resolve(import.meta.dirname, "../../site/public");
/** Inter with its optical sizes, so the card's large type gets Inter's display cut. */
const FONT = resolve(import.meta.dirname, "../../node_modules/@fontsource-variable/inter/files/inter-latin-opsz-normal.woff2");

const BROWSERS = [
  "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
  "/Applications/Chromium.app/Contents/MacOS/Chromium",
  "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
  "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
  "/usr/bin/google-chrome",
  "/usr/bin/chromium",
];

/** The card shows the icon at 128 CSS pixels, which this renders with whole-pixel dither cells. */
const CARD_ICON = 128;

write("favicon.ico", encodeIco([16, 32, 48].map((size) => renderIcon(size, ROUNDED_FRAME))));
write("apple-touch-icon.png", encodePng(renderIcon(180, SQUARE_FRAME)));
for (const size of [192, 512]) write(`icon-${size}.png`, encodePng(renderIcon(size, ROUNDED_FRAME)));

const chrome = process.env.CHROME ?? BROWSERS.find((path) => existsSync(path));
if (!chrome) throw new Error("No Chromium-based browser found; set CHROME to one.");
const images = {
  art: dataUrl("image/png", encodePng(renderCardArt())),
  icon: dataUrl("image/png", encodePng(renderIcon(CARD_ICON, ROUNDED_FRAME))),
  font: dataUrl("font/woff2", readFileSync(FONT)),
};
// Its own profile, so a Chrome that is already open doesn't take the request over.
const work = mkdtempSync(join(tmpdir(), "muon-cards-"));
try {
  for (const card of Object.values(CARDS)) {
    const page = join(work, "card.html");
    writeFileSync(page, cardHtml(card, images));
    const out = join(PUBLIC, card.path);
    run(chrome, [
      "--headless=new",
      `--user-data-dir=${join(work, "profile")}`,
      "--disable-gpu",
      "--hide-scrollbars",
      "--force-device-scale-factor=1",
      `--window-size=${CARD_SIZE.width},${CARD_SIZE.height}`,
      "--virtual-time-budget=2000",
      `--screenshot=${out}`,
      pathToFileURL(page).href,
    ]);
    console.log(out);
  }
} finally {
  rmSync(work, { recursive: true, force: true });
}

function write(name: string, data: Buffer): void {
  const file = join(PUBLIC, name);
  writeFileSync(file, data);
  console.log(file);
}

function dataUrl(type: string, data: Buffer): string {
  return `data:${type};base64,${data.toString("base64")}`;
}

/** Runs `command`, showing its output only if it fails: Chrome logs even when all goes well. */
function run(command: string, args: string[]): void {
  const result = spawnSync(command, args, { encoding: "utf8" });
  if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} failed:\n${result.stderr}`);
}
