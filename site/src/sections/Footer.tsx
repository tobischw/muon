import { VERSION } from "@site/content";
import { linkClick } from "@site/router";

export function Footer() {
  return (
    <footer className="border-t">
      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-6 py-8 text-sm text-muted-foreground">
        <span>Muon {VERSION}</span>
        <span className="flex gap-6">
          <a href="/docs" onClick={linkClick("/docs")} className="hover:text-foreground">
            Docs
          </a>
          <a href="https://github.com/tobischw/muon" className="hover:text-foreground">
            GitHub
          </a>
        </span>
      </div>
    </footer>
  );
}
