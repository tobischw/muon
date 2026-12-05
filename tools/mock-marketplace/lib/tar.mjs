// Deterministic .tgz writing and safe reading, with no dependencies.
//
// Archives are ustar with entries sorted by path, mtime 0, uid/gid 0, empty
// owner names, mode 0644 for files (0755 when executable) and 0755 for
// directories, gzipped at level 9 with a zero mtime and a fixed OS byte. The
// same folder therefore always packs to the same bytes (on the same zlib).

import { gunzipSync, gzipSync } from "node:zlib";

const BLOCK = 512;

/**
 * @param {{path: string, type: "file" | "dir", data?: Buffer, executable?: boolean}[]} entries
 * @returns {Buffer}
 */
export function writeTarGz(entries) {
  const sorted = [...entries].sort((a, b) => (a.path < b.path ? -1 : a.path > b.path ? 1 : 0));
  const blocks = [];
  for (const entry of sorted) {
    const data = entry.type === "file" ? entry.data : Buffer.alloc(0);
    const name = entry.type === "dir" ? `${entry.path.replace(/\/$/, "")}/` : entry.path;
    const mode = entry.type === "dir" || entry.executable ? 0o755 : 0o644;
    blocks.push(header(name, mode, data.length, entry.type === "dir" ? "5" : "0"));
    if (data.length > 0) {
      blocks.push(data, Buffer.alloc((BLOCK - (data.length % BLOCK)) % BLOCK));
    }
  }
  blocks.push(Buffer.alloc(BLOCK * 2));
  const gz = gzipSync(Buffer.concat(blocks), { level: 9 });
  gz[9] = 3; // OS: Unix, whatever platform packed it.
  return gz;
}

function header(name, mode, size, typeflag) {
  const block = Buffer.alloc(BLOCK);
  const { prefix, base } = splitName(name);
  block.write(base, 0, 100, "utf8");
  octal(block, 100, 8, mode);
  octal(block, 108, 8, 0); // uid
  octal(block, 116, 8, 0); // gid
  octal(block, 124, 12, size);
  octal(block, 136, 12, 0); // mtime
  block.fill(" ", 148, 156); // checksum placeholder
  block.write(typeflag, 156, 1, "ascii");
  block.write("ustar\0", 257, 6, "ascii");
  block.write("00", 263, 2, "ascii");
  block.write(prefix, 345, 155, "utf8");
  let sum = 0;
  for (const byte of block) sum += byte;
  block.write(`${sum.toString(8).padStart(6, "0")}\0 `, 148, 8, "ascii");
  return block;
}

function splitName(name) {
  if (Buffer.byteLength(name) <= 100) return { prefix: "", base: name };
  const cut = name.lastIndexOf("/", name.length - 2);
  const prefix = name.slice(0, cut);
  const base = name.slice(cut + 1);
  if (cut < 0 || Buffer.byteLength(prefix) > 155 || Buffer.byteLength(base) > 100) {
    throw new Error(`Path too long for a tar entry: ${name}`);
  }
  return { prefix, base };
}

function octal(block, offset, length, value) {
  block.write(`${value.toString(8).padStart(length - 1, "0")}\0`, offset, length, "ascii");
}

/**
 * Read a .tgz without touching the disk, refusing anything an installer must
 * refuse: links, devices, absolute paths, `..`, and more than `limits` allow.
 * @returns {{entries: {path: string, type: "file" | "dir", data: Buffer, mode: number}[], problems: string[]}}
 */
export function readTarGz(bytes, limits = { maxUnpackedBytes: 100 * 1024 * 1024, maxEntries: 5000 }) {
  const problems = [];
  let tar;
  try {
    tar = gunzipSync(bytes, { maxOutputLength: limits.maxUnpackedBytes + BLOCK * (limits.maxEntries + 2) * 2 });
  } catch (error) {
    return { entries: [], problems: [`not a gzip archive, or larger than ${limits.maxUnpackedBytes} bytes unpacked (${error.message})`] };
  }
  const entries = [];
  let unpacked = 0;
  let offset = 0;
  while (offset + BLOCK <= tar.length) {
    const block = tar.subarray(offset, offset + BLOCK);
    if (block.every((byte) => byte === 0)) break;
    const name = field(block, 0, 100);
    const prefix = field(block, 345, 155);
    const path = prefix ? `${prefix}/${name}` : name;
    const size = parseInt(field(block, 124, 12).trim() || "0", 8);
    const mode = parseInt(field(block, 100, 8).trim() || "0", 8);
    const typeflag = String.fromCharCode(block[156] || 0x30);
    offset += BLOCK;
    const data = tar.subarray(offset, offset + size);
    offset += Math.ceil(size / BLOCK) * BLOCK;

    const problem = entryProblem(path, typeflag);
    if (problem) {
      problems.push(problem);
      continue;
    }
    unpacked += size;
    entries.push({ path: path.replace(/\/$/, ""), type: typeflag === "5" ? "dir" : "file", data: Buffer.from(data), mode });
  }
  if (entries.length > limits.maxEntries) problems.push(`more than ${limits.maxEntries} entries`);
  if (unpacked > limits.maxUnpackedBytes) problems.push(`more than ${limits.maxUnpackedBytes} bytes unpacked`);
  return { entries, problems };
}

function entryProblem(path, typeflag) {
  if (typeflag !== "0" && typeflag !== "5" && typeflag !== "\0") {
    return `${path}: only files and directories are allowed (type ${JSON.stringify(typeflag)})`;
  }
  if (path.startsWith("/") || /^[A-Za-z]:/.test(path) || path.includes("\\")) return `${path}: absolute or Windows path`;
  if (path.split("/").includes("..")) return `${path}: escapes the archive root`;
  return null;
}

function field(block, offset, length) {
  const raw = block.subarray(offset, offset + length);
  const end = raw.indexOf(0);
  return raw.subarray(0, end === -1 ? length : end).toString("utf8");
}
