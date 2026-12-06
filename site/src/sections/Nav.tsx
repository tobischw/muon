import { orbScene } from "@brand/scenes.ts";
import { DitherCanvas } from "@site/components/DitherCanvas";
import { DownloadButton } from "@site/components/DownloadButton";
import { linkClick } from "@site/router";

export function Nav() {
  return (
    <header className="sticky top-0 z-10 border-b bg-background/85 backdrop-blur">
      <nav className="mx-auto flex h-14 max-w-6xl items-center gap-6 px-6 sm:gap-8">
        <a href="#top" className="flex items-center gap-2 font-semibold tracking-tight">
          <DitherCanvas scene={orbScene} width={64} scale={0.5} still />
          Muon
        </a>
        <div className="flex gap-6 text-sm text-muted-foreground">
          <a href="#threads" className="hover:text-foreground max-sm:hidden">
            Threads
          </a>
          <a href="#details" className="hover:text-foreground max-sm:hidden">
            Features
          </a>
          <a href="/docs" onClick={linkClick("/docs")} className="hover:text-foreground">
            Docs
          </a>
        </div>
        <div className="ml-auto">
          <DownloadButton size="sm" />
        </div>
      </nav>
    </header>
  );
}
