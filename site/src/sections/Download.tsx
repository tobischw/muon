import { DitherCanvas } from "@site/components/DitherCanvas";
import { DownloadButton } from "@site/components/DownloadButton";
import { VERSION } from "@site/content";
import { horizonScene } from "@brand/pillar-scenes.ts";

export function Download() {
  return (
    <section id="download" className="mt-40 scroll-mt-14 overflow-hidden">
      <div className="mx-auto flex max-w-6xl flex-col items-center px-6 text-center">
        <h2 className="text-4xl font-semibold tracking-[-0.03em] text-balance sm:text-5xl">Start your first thread.</h2>
        <p className="mt-5 max-w-md text-lg leading-relaxed text-muted-foreground">
          Add a key from Anthropic, OpenAI, Google, OpenRouter or AWS, open a project, and describe what you want built.
        </p>
        <div className="mt-9">
          <DownloadButton />
        </div>
        <p className="mt-5 text-sm text-muted-foreground">Version {VERSION} for macOS</p>
      </div>
      {/* The band's top half is empty sky, so it tucks up under the text. */}
      <div className="mx-auto -mt-8 max-w-7xl sm:-mt-24">
        <DitherCanvas scene={horizonScene} width={240} height={60} fluid />
      </div>
    </section>
  );
}
