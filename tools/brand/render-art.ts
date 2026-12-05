// Renders the onboarding art to PNGs for review, as the app shows it: on the dark and light backgrounds.
// Usage: node tools/brand/render-art.ts <out-dir>
import { mkdirSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { ditherField, paint, paletteColors } from "../../src/features/brand/dither.ts";
import { BRAND_RAMPS, hexToRgb, type Rgb } from "../../src/features/brand/palette.ts";
import { checkpointScene, parallelScene, threadsScene, worktreeScene } from "../../src/features/brand/pillar-scenes.ts";
import { connectScene, folderScene, gaugeScene, orbScene, type Scene } from "../../src/features/brand/scenes.ts";
import { createImage, encodePng, type Image } from "./png.ts";

const CELLS = 64;
const SCALE = 4;
const PAD = 32;
const SCENES: Record<string, Scene> = {
  orb: orbScene,
  threads: threadsScene,
  parallel: parallelScene,
  worktree: worktreeScene,
  checkpoint: checkpointScene,
  connect: connectScene,
  gauge: gaugeScene,
  folder: folderScene,
};
const BACKGROUNDS = { dark: hexToRgb("#171717"), light: hexToRgb("#ffffff") };

const outDir = resolve(process.argv[2] ?? "tools/brand/out");
mkdirSync(outDir, { recursive: true });

const names = Object.keys(SCENES);
const tile = CELLS * SCALE + PAD * 2;
const sheet = createImage(tile * names.length, tile * 2);

for (const [row, theme] of (["dark", "light"] as const).entries()) {
  const ramp = BRAND_RAMPS[theme];
  const colors = paletteColors(ramp.ink.map(hexToRgb), hexToRgb(ramp.accent));
  for (const [column, name] of names.entries()) {
    const indices = ditherField(SCENES[name](0), { width: CELLS, height: CELLS, levels: ramp.ink.length });
    const art = createImage(CELLS, CELLS);
    paint(indices, colors, art.rgba);
    const framed = createImage(tile, tile);
    fill(framed, BACKGROUNDS[theme]);
    blitScaled(art, framed, PAD, PAD, SCALE);
    blitScaled(framed, sheet, column * tile, row * tile, 1);
    const file = join(outDir, `${name}-${theme}.png`);
    writeFileSync(file, encodePng(framed));
    console.log(file);
  }
}
const sheetFile = join(outDir, "onboarding-sheet.png");
writeFileSync(sheetFile, encodePng(sheet));
console.log(sheetFile);

function fill(image: Image, [r, g, b]: Rgb): void {
  for (let i = 0; i < image.rgba.length; i += 4) image.rgba.set([r, g, b, 255], i);
}

/** Copies opaque pixels of `src` into `dst` at (left, top), each scaled to a `scale`×`scale` block. */
function blitScaled(src: Image, dst: Image, left: number, top: number, scale: number): void {
  for (let y = 0; y < src.height * scale; y++) {
    for (let x = 0; x < src.width * scale; x++) {
      const s = (Math.floor(y / scale) * src.width + Math.floor(x / scale)) * 4;
      if (src.rgba[s + 3] === 0) continue;
      dst.rgba.set(src.rgba.subarray(s, s + 4), ((top + y) * dst.width + left + x) * 4);
    }
  }
}
