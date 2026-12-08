// The site's social cards, the picture a pasted link shows (site/public/og*.png): the landing
// page's horizon under a violet night sky, with the app icon, the name and one line above it.
// The art is dithered here; the text needs a browser to set it in Inter (generate-site.ts).
import { ditherField, type Field } from "../../src/features/brand/dither.ts";
import { BRAND_RAMPS, hexToRgb, ICON_TILE, type Rgb } from "../../src/features/brand/palette.ts";
import { horizonScene } from "../../src/features/brand/pillar-scenes.ts";
import { CARD_SIZE, SITE_NAME, type Card } from "../../site/src/seo.ts";
import { createImage, type Image } from "./png.ts";

const { width: WIDTH, height: HEIGHT } = CARD_SIZE;

/** Pixels per dither cell: coarse enough that the art still reads as dithered in a small preview. */
const CELL = 5;

/**
 * The horizon band, 4:1 like the landing page's but wider than the card, so the planet's curve is
 * gentle and the orbit runs off both edges. Its top half is empty sky, under the text. It sits a
 * little above the card's bottom edge, with the planet going on below, to keep the muon clear of it.
 */
const BAND = { width: 1600, bottom: HEIGHT - 28 } as const;

const RAMP = BRAND_RAMPS.dark;
const COLORS: Rgb[] = [...RAMP.ink.map(hexToRgb), hexToRgb(RAMP.accent)];
const SKY_TOP = hexToRgb(ICON_TILE.top);
const SKY_BOTTOM = hexToRgb(ICON_TILE.bottom);

/** The text colors, from the top of the ink ramp so they sit with the art. */
export const CARD_INK = { name: "#ffffff", line: RAMP.ink[4], label: RAMP.ink[3] } as const;

const horizon = horizonScene(0);

/** The card in pixels: x 0–1200 left to right, y 0–630 top to bottom. */
function scene(x: number, y: number) {
  const bandHeight = BAND.width / 4;
  const u = (x - WIDTH / 2) / (BAND.width / 2);
  const v = ((y - (BAND.bottom - bandHeight)) / bandHeight) * 2 - 1;
  return horizon(u, v);
}

const field: Field = (u, v) => scene(((u + 1) / 2) * WIDTH, ((v + 1) / 2) * HEIGHT);

/** The card's background: sky and horizon, with no text. */
export function renderCardArt(): Image {
  const columns = WIDTH / CELL;
  const rows = Math.ceil(HEIGHT / CELL);
  const cells = ditherField(field, { width: columns, height: rows, levels: RAMP.ink.length });
  const image = createImage(WIDTH, HEIGHT);
  for (let y = 0; y < HEIGHT; y++) {
    const sky = mix(SKY_TOP, SKY_BOTTOM, y / HEIGHT);
    for (let x = 0; x < WIDTH; x++) {
      const index = cells[Math.floor(y / CELL) * columns + Math.floor(x / CELL)];
      const [r, g, b] = index > 0 ? COLORS[index - 1] : sky;
      image.rgba.set([Math.round(r), Math.round(g), Math.round(b), 255], (y * WIDTH + x) * 4);
    }
  }
  return image;
}

/** The card as a page for a browser to screenshot, with its images and font inlined as data URLs. */
export function cardHtml(card: Card, images: { art: string; icon: string; font: string }): string {
  return `<!doctype html>
<meta charset="utf-8">
<style>
  @font-face { font-family: Inter; src: url(${images.font}) format("woff2"); font-weight: 100 900; }
  * { margin: 0; }
  html, body { width: ${WIDTH}px; height: ${HEIGHT}px; overflow: hidden; }
  body { background: url(${images.art}); font-family: Inter; -webkit-font-smoothing: antialiased; }
  main { position: absolute; left: 88px; top: 92px; }
  h1 { display: flex; align-items: center; gap: 30px; color: ${CARD_INK.name}; font-size: 132px; font-weight: 600; letter-spacing: -0.045em; line-height: 1; }
  h1 img { width: 128px; height: 128px; }
  h1 span { color: ${CARD_INK.label}; font-weight: 500; }
  p { margin-top: 40px; max-width: 980px; color: ${CARD_INK.line}; font-size: 48px; font-weight: 500; letter-spacing: -0.02em; line-height: 1.2; }
</style>
<main>
  <h1><img src="${images.icon}" alt="">${SITE_NAME}${card.label ? ` <span>${card.label}</span>` : ""}</h1>
  <p>${card.line}</p>
</main>
`;
}

function mix(a: Rgb, b: Rgb, t: number): Rgb {
  return [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t];
}
