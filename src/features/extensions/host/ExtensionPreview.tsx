import { useEffect, useState } from "react";
import { api } from "@/lib/api";
import type { FrameContext } from "@/lib/extension-host-api";
import type { AgentId } from "@/lib/protocol";
import { ExtensionFrame } from "./ExtensionFrame";
import type { CodePreview } from "./previews";

interface ExtensionPreviewProps {
  preview: CodePreview;
  agentId: AgentId;
  path: string;
  /** Increases whenever the file changes; the frame gets the new contents. */
  version: number;
}

type FileContents = { text: string } | { base64: string } | null;

/** Reads the file for the frame: as text, or as base64 when it isn't text (images). */
async function readContents(agentId: AgentId, path: string): Promise<FileContents> {
  try {
    return { text: await api.readFile(agentId, path) };
  } catch {
    const dataUrl = await api.readAsset(agentId, path).catch(() => null);
    return dataUrl ? { base64: dataUrl.slice(dataUrl.indexOf(",") + 1) } : null;
  }
}

/** A file rendered by an extension's code preview. The frame needs no files:read; it gets this file only. */
export function ExtensionPreview({ preview, agentId, path, version }: ExtensionPreviewProps) {
  const [contents, setContents] = useState<FileContents>(null);
  useEffect(() => {
    let cancelled = false;
    void readContents(agentId, path).then((read) => !cancelled && setContents(read));
    return () => {
      cancelled = true;
    };
  }, [agentId, path, version]);

  const context: FrameContext = { surface: "preview", previewId: preview.id, threadId: agentId, file: { path, version, ...contents } };
  return <ExtensionFrame extensionId={preview.extensionId} entry={preview.entry} context={context} />;
}
