import { VERSION } from "@site/content";

export function Footer() {
  return (
    <footer className="border-t">
      <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-4 px-6 py-8 text-sm text-muted-foreground">
        <span>Muon {VERSION}</span>
        <span>A development environment for coding agents</span>
      </div>
    </footer>
  );
}
