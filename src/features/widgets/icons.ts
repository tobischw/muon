// The icons a widget button may name. Unknown names show no icon.
import { Check, Copy, Download, ExternalLink, Eye, Play, RefreshCw, Rocket, Send, SquareTerminal, type LucideIcon } from "lucide-react";

const ICONS: Readonly<Record<string, LucideIcon>> = {
  play: Play,
  "external-link": ExternalLink,
  terminal: SquareTerminal,
  copy: Copy,
  send: Send,
  check: Check,
  "refresh-cw": RefreshCw,
  rocket: Rocket,
  eye: Eye,
  download: Download,
};

export function widgetIcon(name: string | null): LucideIcon | null {
  const key = name?.trim().toLowerCase() ?? "";
  return Object.hasOwn(ICONS, key) ? ICONS[key] : null;
}
