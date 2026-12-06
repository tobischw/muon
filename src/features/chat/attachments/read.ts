// Turning attached files into what the engine receives: base64, plus a model-sized copy of images.
import type { AttachmentUpload } from "@/lib/protocol";
import { MAX_MODEL_IMAGE_BYTES, MODEL_IMAGE_TYPES, fitImage } from "./rules";
import type { DraftAttachment } from "./store";

/** Tried in order. PNG keeps transparency (logos, icons); photos usually only fit as JPEG. */
const ENCODINGS: readonly [type: string, quality?: number][] = [["image/png"], ["image/jpeg", 0.85], ["image/jpeg", 0.7]];

export function toUploads(drafts: readonly DraftAttachment[]): Promise<AttachmentUpload[]> {
  return Promise.all(drafts.map(toUpload));
}

async function toUpload({ file, kind }: DraftAttachment): Promise<AttachmentUpload> {
  const data = await base64Of(file);
  const modelImage = kind === "image" ? await modelImageOf(file, data) : null;
  return { name: file.name, data, modelImage };
}

/**
 * The image as the model should see it: the file itself when it already fits, otherwise
 * redrawn with its long edge fitted, as PNG or, if that's too large, JPEG. Null when the
 * browser can't decode it; the engine then attaches it as a plain file.
 */
async function modelImageOf(file: File, data: string): Promise<string | null> {
  let bitmap: ImageBitmap;
  try {
    bitmap = await createImageBitmap(file);
  } catch {
    return null;
  }
  try {
    const size = fitImage(bitmap.width, bitmap.height);
    const fits = size.width === bitmap.width && size.height === bitmap.height;
    if (fits && MODEL_IMAGE_TYPES.has(file.type) && file.size <= MAX_MODEL_IMAGE_BYTES) return data;

    const canvas = document.createElement("canvas");
    canvas.width = size.width;
    canvas.height = size.height;
    canvas.getContext("2d")?.drawImage(bitmap, 0, 0, size.width, size.height);
    for (const [type, quality] of ENCODINGS) {
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, type, quality));
      if (blob && blob.size <= MAX_MODEL_IMAGE_BYTES) return base64Of(blob);
    }
    return null;
  } finally {
    bitmap.close();
  }
}

/** A blob's bytes as base64, read natively (a data: URL without its prefix). */
export function base64Of(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result).split(",", 2)[1] ?? "");
    reader.onerror = () => reject(reader.error ?? new Error(`Couldn't read ${blob instanceof File ? blob.name : "a file"}`));
    reader.readAsDataURL(blob);
  });
}
