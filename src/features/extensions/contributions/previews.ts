// Contributed file-type mappings, for the file preview.
import { useMemo } from "react";
import type { PreviewMapping } from "@/features/preview/kind";
import type { PreviewContribution } from "@/lib/protocol";
import { useExtensions } from "../store";

const NONE: PreviewContribution[] = [];

/** Mappings from active extensions, in the engine's order (which settles ties). */
export function usePreviewMappings(): PreviewMapping[] {
  const previews = useExtensions((s) => s.contributions?.previews ?? NONE);
  return useMemo(() => previews.flatMap((p) => (p.form === "mapping" ? [{ extensions: p.extensions, as: p.as }] : [])), [previews]);
}
