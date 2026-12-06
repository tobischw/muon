import { NO_EDITOR } from "@site/content";

/** The idea behind Muon: agents write the code, so the environment is built around them, not an editor. */
export function NoEditor() {
  return (
    <section id="idea" className="mx-auto max-w-6xl scroll-mt-14 px-6 pt-32">
      <div className="max-w-2xl">
        <h2 className="text-4xl font-semibold tracking-[-0.03em] text-balance">Agents write the code. You run the project.</h2>
        <p className="mt-5 text-lg leading-relaxed text-muted-foreground text-pretty">
          The IDE was built around a text editor, because people typed every line. Muon is built around the agents that type it now. To change
          code, you talk to an agent. Everything else in the window helps you run many agents and see what each one does.
        </p>
      </div>
      <div className="mt-14 grid gap-x-12 gap-y-10 sm:grid-cols-3">
        {NO_EDITOR.map(({ icon: Icon, title, body }) => (
          <article key={title}>
            <Icon className="size-5 text-muted-foreground" strokeWidth={1.75} aria-hidden />
            <h3 className="mt-4 text-lg font-semibold tracking-tight">{title}</h3>
            <p className="mt-2 leading-relaxed text-muted-foreground text-pretty">{body}</p>
          </article>
        ))}
      </div>
    </section>
  );
}
