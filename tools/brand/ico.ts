// Icon files (.ico) that hold PNGs, which every current browser reads as a favicon.
import { encodePng, type Image } from "./png.ts";

/** An .ico holding each of `images` as a PNG. Each must be at most 256 pixels square. */
export function encodeIco(images: Image[]): Buffer {
  const pngs = images.map(encodePng);
  const header = Buffer.alloc(6);
  header.writeUInt16LE(1, 2); // type: icon
  header.writeUInt16LE(images.length, 4);
  let offset = header.length + 16 * images.length;
  const entries = images.map((image, i) => {
    const entry = Buffer.alloc(16);
    entry[0] = image.width % 256; // 0 means 256
    entry[1] = image.height % 256;
    entry.writeUInt16LE(1, 4); // color planes
    entry.writeUInt16LE(32, 6); // bits per pixel
    entry.writeUInt32LE(pngs[i].length, 8);
    entry.writeUInt32LE(offset, 12);
    offset += pngs[i].length;
    return entry;
  });
  return Buffer.concat([header, ...entries, ...pngs]);
}
