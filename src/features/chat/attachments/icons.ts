import { File, FileCode, FileImage, FileText, type LucideIcon } from "lucide-react";
import type { AttachmentKind } from "@/lib/protocol";

export const ATTACHMENT_ICON: Record<AttachmentKind, LucideIcon> = {
  image: FileImage,
  pdf: FileText,
  text: FileCode,
  file: File,
};
