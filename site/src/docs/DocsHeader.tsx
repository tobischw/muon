import { Menu, X } from "lucide-react";
import { orbScene } from "@brand/scenes.ts";
import { DitherCanvas } from "@site/components/DitherCanvas";
import { DownloadButton } from "@site/components/DownloadButton";
import { linkClick } from "@site/router";
import { DOCS_BASE } from "./routes";

export function DocsHeader({ menuOpen, onMenu }: { menuOpen: boolean; onMenu: () => void }) {
  return (
    <header className="sticky top-0 z-30 border-b bg-background/85 backdrop-blur">
      <nav className="mx-auto flex h-14 max-w-7xl items-center gap-3 px-5 sm:px-8">
        <button
          type="button"
          onClick={onMenu}
          aria-label={menuOpen ? "Close menu" : "Open menu"}
          aria-expanded={menuOpen}
          aria-controls="docs-sidebar"
          className="-ml-2 inline-flex size-9 items-center justify-center rounded-md hover:bg-accent lg:hidden"
        >
          {menuOpen ? <X className="size-5" strokeWidth={1.75} /> : <Menu className="size-5" strokeWidth={1.75} />}
        </button>
        <a href="/" onClick={linkClick("/")} className="flex items-center gap-2 font-semibold tracking-tight">
          <DitherCanvas scene={orbScene} width={64} scale={0.5} still />
          Muon
        </a>
        <a href={DOCS_BASE} onClick={linkClick(DOCS_BASE)} className="text-muted-foreground hover:text-foreground">
          Docs
        </a>
        <div className="ml-auto flex items-center gap-5">
          <a href="https://github.com/tobischw/muon" target="_blank" rel="noreferrer" className="text-sm text-muted-foreground hover:text-foreground max-sm:hidden">
            GitHub
          </a>
          <div className="max-sm:hidden">
            <DownloadButton size="sm" />
          </div>
        </div>
      </nav>
    </header>
  );
}
