import { AppWindow, File, FileCode, FileImage, FileText, Workflow, type LucideIcon } from "lucide-react";
import type { PreviewKind } from "./kind";

const ICONS: Record<PreviewKind, LucideIcon> = {
  markdown: FileText,
  html: AppWindow,
  svg: FileImage,
  mermaid: Workflow,
  image: FileImage,
  code: FileCode,
  binary: File,
};

export function previewIcon(kind: PreviewKind): LucideIcon {
  return ICONS[kind];
}
