// Files from the thread's worktree as Claude content blocks: text as plain-text documents, PDFs
// as base64 documents, images as image blocks. The same blocks are valid in a user turn and
// inside a tool_result, so first messages and file-request answers share them.
import type Anthropic from "@anthropic-ai/sdk";
import type { SharedFile } from "./a2a.ts";

export type FileBlock = Anthropic.Beta.BetaTextBlockParam | Anthropic.Beta.BetaImageBlockParam | Anthropic.Beta.BetaRequestDocumentBlock;

/** Text is capped lower than images and PDFs: a megabyte of source is already a quarter of a million tokens. */
export const MAX_TEXT_BYTES = 1024 * 1024;
/** The API's limit for one image; PDFs get the same, which keeps a few of them under the request limit. */
export const MAX_BINARY_BYTES = 5 * 1024 * 1024;

const TEXT_TYPES = new Set(["text/plain", "text/markdown", "application/json"]);
const IMAGE_TYPES = new Set(["image/png", "image/jpeg", "image/gif", "image/webp"]);

/** One or two blocks per file, in order. A file Mika can't forward becomes a line saying why, so Claude knows it's missing. */
export function fileBlocks(files: SharedFile[]): FileBlock[] {
  return files.flatMap((file): FileBlock[] => {
    const size = Buffer.byteLength(file.bytes, "base64");
    const isText = TEXT_TYPES.has(file.mediaType);
    if (!isText && !IMAGE_TYPES.has(file.mediaType) && file.mediaType !== "application/pdf") {
      return [{ type: "text", text: `${file.path} was not passed on: Mika can't read ${file.mediaType} files.` }];
    }
    const limit = isText ? MAX_TEXT_BYTES : MAX_BINARY_BYTES;
    if (size > limit) {
      return [{ type: "text", text: `${file.path} was not passed on: it's over Mika's ${megabytes(limit)} limit.` }];
    }
    if (isText) {
      const data = Buffer.from(file.bytes, "base64").toString("utf8");
      return [{ type: "document", title: file.path, source: { type: "text", media_type: "text/plain", data } }];
    }
    if (file.mediaType === "application/pdf") {
      return [{ type: "document", title: file.path, source: { type: "base64", media_type: "application/pdf", data: file.bytes } }];
    }
    // Image blocks have no title, so a line before each says which file it is.
    const media_type = file.mediaType as Anthropic.Beta.BetaBase64ImageSource["media_type"];
    return [
      { type: "text", text: file.path },
      { type: "image", source: { type: "base64", media_type, data: file.bytes } },
    ];
  });
}

/** What the conversation memory keeps instead of the bytes. */
export function sharedNote(paths: string[]): string {
  return paths.length > 0 ? `[shared files: ${paths.join(", ")}]` : "";
}

function megabytes(bytes: number): string {
  return `${bytes / (1024 * 1024)} MB`;
}
