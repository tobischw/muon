import { File, FileCode, FileCog, FileImage, FileJson, FileText, Workflow, type LucideIcon } from "lucide-react";

const BY_EXTENSION: Record<string, LucideIcon> = {
  ts: FileCode, tsx: FileCode, js: FileCode, jsx: FileCode, mjs: FileCode, rs: FileCode, py: FileCode,
  go: FileCode, swift: FileCode, rb: FileCode, java: FileCode, kt: FileCode, c: FileCode, h: FileCode,
  cpp: FileCode, cs: FileCode, php: FileCode, css: FileCode, scss: FileCode, html: FileCode, vue: FileCode,
  svelte: FileCode, sh: FileCode, sql: FileCode,
  json: FileJson,
  md: FileText, mdx: FileText, txt: FileText,
  mmd: Workflow, mermaid: Workflow,
  png: FileImage, jpg: FileImage, jpeg: FileImage, gif: FileImage, webp: FileImage, svg: FileImage, ico: FileImage,
  toml: FileCog, yaml: FileCog, yml: FileCog, lock: FileCog, env: FileCog, ini: FileCog,
};

export function fileIcon(name: string): LucideIcon {
  const ext = name.slice(name.lastIndexOf(".") + 1).toLowerCase();
  return BY_EXTENSION[ext] ?? File;
}
