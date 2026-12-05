import { orbScene } from "@brand/scenes.ts";
import { DitherCanvas } from "@site/components/DitherCanvas";
import { DownloadButton } from "@site/components/DownloadButton";

export function Nav() {
  return (
    <header className="sticky top-0 z-10 border-b bg-background/85 backdrop-blur">
      <nav className="mx-auto flex h-14 max-w-6xl items-center gap-8 px-6">
        <a href="#top" className="flex items-center gap-2 font-semibold tracking-tight">
          <DitherCanvas scene={orbScene} width={64} scale={0.5} still />
          Muon
        </a>
        <div className="hidden gap-6 text-sm text-muted-foreground sm:flex">
          <a href="#threads" className="hover:text-foreground">
            Threads
          </a>
          <a href="#details" className="hover:text-foreground">
            Features
          </a>
        </div>
        <div className="ml-auto">
          <DownloadButton size="sm" />
        </div>
      </nav>
    </header>
  );
}
