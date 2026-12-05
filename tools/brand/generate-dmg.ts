// Regenerates the DMG window's background: renders it at 1x and 2x, then joins both into one TIFF,
// so Finder shows the sharp one on Retina screens. Needs macOS (tiffutil).
// Usage: pnpm brand:dmg [out-dir for the PNGs, to review them]
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { renderDmgBackground } from "./dmg.ts";
import { encodePng } from "./png.ts";

const OUT = resolve(import.meta.dirname, "../../src-tauri/dmg/background.tiff");
const review = process.argv[2] ? resolve(process.argv[2]) : null;

const work = review ?? mkdtempSync(join(tmpdir(), "muon-dmg-"));
try {
  mkdirSync(work, { recursive: true });
  mkdirSync(resolve(OUT, ".."), { recursive: true });
  const standard = join(work, "background.png");
  const retina = join(work, "background@2x.png");
  writeFileSync(standard, encodePng(renderDmgBackground(1)));
  writeFileSync(retina, encodePng(renderDmgBackground(2)));
  run("tiffutil", ["-cathidpicheck", standard, retina, "-out", OUT]);
  console.log(OUT);
} finally {
  if (!review) rmSync(work, { recursive: true, force: true });
}

function run(command: string, args: string[]): void {
  const result = spawnSync(command, args, { stdio: "inherit" });
  if (result.status !== 0) throw new Error(`${command} ${args.join(" ")} failed`);
}
