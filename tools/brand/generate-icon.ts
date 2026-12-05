// Regenerates the app icon: renders the 1024 master, lets `tauri icon` derive every platform format,
// then replaces the macOS sizes with ones rendered for their size, so small icons stay legible.
// Usage: pnpm brand:icon
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { renderIcon } from "./icon.ts";
import { encodePng } from "./png.ts";

const ICONS = resolve(import.meta.dirname, "../../src-tauri/icons");
const MASTER = join(ICONS, "app-icon.png");

/** The PNGs named in tauri.conf.json's bundle.icon, besides the icns and ico. */
const BUNDLE_PNGS: Record<string, number> = { "32x32.png": 32, "128x128.png": 128, "128x128@2x.png": 256, "icon.png": 512 };

/** An .iconset's entries: point size, and whether it is the @2x variant. */
const ICONSET: Array<[points: number, retina: boolean]> = [16, 32, 128, 256, 512].flatMap((p) => [
  [p, false] as [number, boolean],
  [p, true] as [number, boolean],
]);

writeFileSync(MASTER, encodePng(renderIcon(1024)));
console.log(`master  ${MASTER}`);

// Muon ships for desktop only: drop the mobile and extra sizes `tauri icon` adds.
const existing = new Set(readdirSync(ICONS));
run("pnpm", ["tauri", "icon", MASTER, "--output", ICONS]);
for (const entry of readdirSync(ICONS)) {
  if (!existing.has(entry)) rmSync(join(ICONS, entry), { recursive: true, force: true });
}

for (const [name, size] of Object.entries(BUNDLE_PNGS)) writeFileSync(join(ICONS, name), encodePng(renderIcon(size)));

const work = mkdtempSync(join(tmpdir(), "muon-icon-"));
try {
  const iconset = join(work, "icon.iconset");
  mkdirSync(iconset);
  for (const [points, retina] of ICONSET) {
    const name = `icon_${points}x${points}${retina ? "@2x" : ""}.png`;
    writeFileSync(join(iconset, name), encodePng(renderIcon(retina ? points * 2 : points)));
  }
  run("iconutil", ["-c", "icns", iconset, "-o", join(ICONS, "icon.icns")]);
} finally {
  rmSync(work, { recursive: true, force: true });
}
console.log("done");

function run(command: string, args: string[]): void {
  const result = spawnSync(command, args, { stdio: "inherit" });
  if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} failed`);
}
