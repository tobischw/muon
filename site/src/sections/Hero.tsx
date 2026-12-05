import { orbScene } from "@brand/scenes.ts";
import { AppShot } from "@site/app-shot/AppShot";
import { DitherCanvas } from "@site/components/DitherCanvas";
import { DownloadButton } from "@site/components/DownloadButton";
import { VERSION } from "@site/content";

export function Hero() {
  return (
    <section id="top" className="mx-auto max-w-6xl px-6 pt-16 sm:pt-24">
      <div className="grid items-center gap-12 md:grid-cols-[1fr_auto]">
        <div className="max-w-xl">
          <h1 className="text-5xl font-semibold tracking-[-0.035em] text-balance sm:text-6xl">Run many agents. Follow every one.</h1>
          <p className="mt-6 text-lg leading-relaxed text-muted-foreground text-pretty">
            Muon is a desktop app for building software with AI agents. Each task gets its own thread, branch and subagents, and you can see what every
            one of them is doing right now.
          </p>
          <div className="mt-9 flex flex-wrap items-center gap-3">
            <DownloadButton />
            <a href="#threads" className="inline-flex h-11 items-center rounded-lg border px-5 text-[15px] font-medium hover:bg-accent">
              How it works
            </a>
          </div>
          <p className="mt-5 text-sm text-muted-foreground">Version {VERSION} for macOS. Bring your own API key.</p>
        </div>
        <DitherCanvas scene={orbScene} width={96} scale={4} label="Muon: a dithered orb with a particle in orbit" className="mx-auto max-md:hidden" />
      </div>
      <div className="mt-16 sm:mt-24">
        <AppShot />
      </div>
    </section>
  );
}
