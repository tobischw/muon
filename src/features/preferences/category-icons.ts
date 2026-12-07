// An icon for each Settings category in the nav. Extension categories use the extension's own icon.
import {
  Bell,
  BookOpen,
  Bot,
  Cable,
  Code,
  Compass,
  Download,
  FolderGit2,
  Globe,
  MessagesSquare,
  Palette,
  PenLine,
  Plug,
  ScrollText,
  Server,
  Shield,
  SlidersHorizontal,
  Store,
  Users,
  WandSparkles,
  Wrench,
  type LucideIcon,
} from "lucide-react";

const ICONS: Readonly<Record<string, LucideIcon>> = {
  "Agents + Models": Bot,
  Providers: Plug,
  "External agents": Users,
  Skills: WandSparkles,
  Instructions: ScrollText,
  Context: BookOpen,
  Writing: PenLine,
  Permissions: Shield,
  Tools: Wrench,
  "MCP servers": Cable,
  Computers: Server,
  Threads: MessagesSquare,
  Projects: FolderGit2,
  Browser: Compass,
  Appearance: Palette,
  Editor: Code,
  Notifications: Bell,
  Updates: Download,
  Marketplace: Store,
  "Web kit": Globe,
};

/** A core category's icon; a category without one gets the generic settings icon. */
export function categoryIcon(name: string): LucideIcon {
  return Object.hasOwn(ICONS, name) ? ICONS[name] : SlidersHorizontal;
}
