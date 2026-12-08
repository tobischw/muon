import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import type { ContributionSummary, EditorThemeContribution, ThemeVariant } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { contributedAgentId } from "@/features/external/agent-row";
import { AgentSwitch } from "@/features/external/AgentSwitch";
import { shareSummary } from "@/features/external/share";
import { useAgentEnabled, useExternalAgents } from "@/features/external/store";
import { openPreferencesAt } from "@/features/preferences/host";
import { McpServerRow } from "@/features/project/McpServerRow";
import { useMcpServers } from "@/features/project/use-project-tools";
import { applyPreset } from "./actions";
import { CONTRIBUTION_LABEL, type ContributionKind } from "./contributes";
import { commandLabel } from "./contributions/commands";
import { selectColorTheme, selectEditorTheme } from "./contributions/color-theme";
import { editorSwatch } from "./contributions/editor-themes";
import { isSafeColor } from "./contributions/themes";
import { useExtensions } from "./store";
import { browseContributions } from "./view";

/** Exactly what an installed extension adds, grouped by kind. */
export function ContributionsList({ extensionId, contributions }: { extensionId: string; contributions: ContributionSummary }) {
  const c = contributions;
  const settingsCategory = c.settings[0]?.category;
  return (
    <div className="flex flex-col gap-6">
      <Group title="Skills" kind="skills" count={c.skills.length}>
        {c.skills.map((s) => (
          <Item key={s.name} title={s.name} detail={s.description} />
        ))}
      </Group>
      <Group title="Instructions" count={c.instructions.length}>
        {c.instructions.map((i) => (
          <li key={i.id} className="text-sm">
            <details>
              <summary className="cursor-default">
                {i.id} <span className="text-muted-foreground">· {i.roles.join(", ")}</span>
              </summary>
              <pre className="selectable mt-1 font-sans text-sm whitespace-pre-wrap text-muted-foreground">{i.text}</pre>
            </details>
          </li>
        ))}
      </Group>
      <Group title="Writing styles" count={c.writingStyles.length}>
        {c.writingStyles.map((w) => (
          <Item key={w.id} title={w.title} detail={w.description} />
        ))}
      </Group>
      <Group title="Model providers" kind="providers" count={c.providers.length}>
        {c.providers.map((p) => (
          <Item key={p.id} title={p.name} detail={p.models.join(", ") || "No models listed"} />
        ))}
      </Group>
      <McpServers extensionId={extensionId} servers={c.mcpServers} />
      <Group title="Hooks" kind="hooks" count={c.hooks.length}>
        {c.hooks.map((h, index) => (
          <Item key={index} title={h.matcher ? `${h.event} · ${h.matcher}` : h.event} code={h.command} />
        ))}
      </Group>
      <Group title="External agents" kind="externalAgents" count={c.externalAgents.length}>
        {c.externalAgents.map((a) => (
          <ExternalAgentItem key={a.id} extensionId={extensionId} agent={a} />
        ))}
      </Group>
      <Group title="Commands" kind="commands" count={c.commands.length}>
        {c.commands.map((cmd) => (
          <Item key={cmd.id} title={commandLabel(cmd)} code={cmd.action.kind === "shell" ? cmd.action.command : null} detail={cmd.action.kind === "prompt" ? cmd.action.text : null} />
        ))}
      </Group>
      <Group
        title="Settings"
        kind="settings"
        count={c.settings.length}
        action={settingsCategory && <Button variant="ghost" size="xs" className="text-muted-foreground" onClick={() => openPreferencesAt(settingsCategory)}>Open in Settings</Button>}
      >
        {c.settings.map((s) => (
          <Item key={s.key} title={s.title} code={s.key} />
        ))}
      </Group>
      <Group title="Themes" kind="themes" count={c.themes.length}>
        {c.themes.map((t) => (
          <li key={t.id} className="flex items-center gap-3 text-sm">
            <Swatches variant={t.light} />
            <Swatches variant={t.dark} />
            <span className="flex-1">{t.title}</span>
            <Button variant="ghost" size="xs" className="text-muted-foreground" onClick={() => selectColorTheme(t.id)}>
              Use
            </Button>
          </li>
        ))}
      </Group>
      <Group title="Editor themes" kind="editorThemes" count={c.editorThemes.length}>
        {c.editorThemes.map((t) => (
          <li key={t.id} className="flex items-center gap-3 text-sm">
            <EditorSwatch theme={t} />
            <span className="flex-1">
              {t.title} <span className="text-muted-foreground">· {t.appearance === "dark" ? "Dark" : "Light"}</span>
            </span>
            <Button variant="ghost" size="xs" className="text-muted-foreground" onClick={() => selectEditorTheme(t.id)}>
              Use
            </Button>
          </li>
        ))}
      </Group>
      <Group title="File types" kind="previews" count={c.previews.length}>
        {c.previews.map((p, index) => (
          <Item key={index} title={p.extensions.map((e) => `.${e}`).join(", ")} detail={p.form === "mapping" ? `Previewed as ${p.as}` : p.title} />
        ))}
      </Group>
      <Group title="Panels" kind="panels" count={c.panels.length}>
        {c.panels.map((p) => (
          <Item key={p.id} title={p.title} detail={`Follows the ${p.scope === "global" ? "app" : p.scope}`} />
        ))}
      </Group>
      <Group title="Permission presets" count={c.permissionPresets.length}>
        {c.permissionPresets.map((p) => (
          <li key={p.id} className="flex items-start gap-3 text-sm">
            <span className="flex min-w-0 flex-1 flex-col">
              <span>{p.title}</span>
              <span className="text-muted-foreground">{p.description}</span>
              <code className="selectable font-mono text-xs break-all text-muted-foreground">{p.commands.join("  ")}</code>
            </span>
            <Button variant="outline" size="xs" onClick={() => void applyPreset(extensionId, p.id, p.title)}>
              Apply to project
            </Button>
          </li>
        ))}
      </Group>
      <Group title="Layout profiles" count={c.layoutProfiles.length}>
        {c.layoutProfiles.map((p) => (
          <Item key={p.id} title={p.title} detail={p.description} />
        ))}
      </Group>
      <Group title="Composer buttons" count={c.composerActions.length}>
        {c.composerActions.map((a) => (
          <Item key={a.command} title={a.command} />
        ))}
      </Group>
      <Group title="Task list buttons" count={c.taskListActions.length}>
        {c.taskListActions.map((a) => (
          <Item key={a.command} title={a.title} detail={a.command} />
        ))}
      </Group>
      <Group title="Menu items" kind="menus" count={c.menus.length}>
        {c.menus.map((m) => (
          <Item key={`${m.menu}:${m.command}`} title={m.title} detail={`In ${m.menu} menus${m.when ? `, when ${m.when}` : ""}`} />
        ))}
      </Group>
      <Group title="Thread marks" kind="threadMarks" count={c.threadMarks.length}>
        {c.threadMarks.map((m) => (
          <Item key={m.id} title={m.tooltip} detail={m.icon} />
        ))}
      </Group>
      {c.main && (
        <Group title="Background page" count={1}>
          <Item title={c.main.activation === "startup" ? "Starts with Muon" : "Starts when first used"} />
        </Group>
      )}
    </div>
  );
}

/** The extension's MCP servers, with their state in the project in front once they run there. */
function McpServers({ extensionId, servers }: { extensionId: string; servers: ContributionSummary["mcpServers"] }) {
  const projectId = useExtensions((s) => s.projectId);
  const projectName = useWorkspace((s) => s.projects.find((p) => p.id === projectId)?.name);
  const load = useMcpServers(servers.length > 0 ? projectId : null);
  const statuses = load.status === "ready" ? load.data.filter((s) => s.extensionId === extensionId) : [];
  if (statuses.length === 0) {
    return (
      <Group title="MCP servers" kind="mcpServers" count={servers.length}>
        {servers.map((m) => (
          <Item key={m.name} title={m.name} code={m.target} />
        ))}
      </Group>
    );
  }
  return (
    <Group title="MCP servers" kind="mcpServers" count={statuses.length} action={projectName && <span className="text-xs font-normal text-muted-foreground">In {projectName}</span>}>
      {statuses.map((server) => (
        <McpServerRow key={server.name} server={server} />
      ))}
    </Group>
  );
}

/** One external agent, with the same on/off switch as Settings → External agents. */
function ExternalAgentItem({ extensionId, agent }: { extensionId: string; agent: ContributionSummary["externalAgents"][number] }) {
  const id = contributedAgentId(extensionId, agent.id);
  const enabled = useAgentEnabled(id);
  // Its skills, from its Agent Card once Muon has read it.
  const skills = useExternalAgents(null).find((a) => a.id === id)?.card?.skills ?? [];
  const detail = enabled ? [agent.description, `${shareSummary(agent.share)} when mentioned.`].filter(Boolean).join(" ") : "Off: can't be mentioned.";
  return (
    <li className="flex items-start gap-3">
      <span className="flex min-w-0 flex-1 flex-col text-sm">
        <span className={enabled ? undefined : "text-muted-foreground"}>
          {agent.name} · {agent.source}
        </span>
        <span className="text-muted-foreground">{detail}</span>
        {enabled && skills.length > 0 && (
          <span className="text-muted-foreground" title={skills.map((s) => `${s.name}: ${s.description}`).join("\n")}>
            Skills: {skills.map((s) => s.name).join(", ")}
          </span>
        )}
        <code className="selectable font-mono text-xs break-all text-muted-foreground">{agent.url}</code>
      </span>
      <AgentSwitch id={id} name={agent.name} enabled={enabled} />
    </li>
  );
}

interface GroupProps {
  title: string;
  /** Makes the title a link to the Marketplace filtered to this kind. */
  kind?: ContributionKind;
  count: number;
  action?: ReactNode;
  children: ReactNode;
}

function Group({ title, kind, count, action, children }: GroupProps) {
  if (count === 0) return null;
  return (
    <section className="flex flex-col gap-2">
      <h3 className="flex items-center gap-2 text-sm font-semibold">
        {kind ? (
          <button
            type="button"
            onClick={() => browseContributions(kind)}
            title={`Find more: ${CONTRIBUTION_LABEL[kind]}`}
            className="underline-offset-2 hover:underline"
          >
            {title}
          </button>
        ) : (
          title
        )}
        <span className="font-normal text-muted-foreground tabular-nums">{count}</span>
        <span className="flex-1" />
        {action}
      </h3>
      <ul className="flex flex-col gap-2">{children}</ul>
    </section>
  );
}

function Item({ title, detail, code }: { title: string; detail?: string | null; code?: string | null }) {
  return (
    <li className="flex flex-col text-sm">
      <span>{title}</span>
      {detail && <span className="text-muted-foreground">{detail}</span>}
      {code && <code className="selectable font-mono text-xs break-all text-muted-foreground">{code}</code>}
    </li>
  );
}

/** A theme variant at a glance: background with its foreground and primary. */
function Swatches({ variant }: { variant: ThemeVariant | null }) {
  if (!variant) return <span className="size-5 shrink-0" />;
  // Values are validated by the engine; checked again since they go into style attributes.
  const color = (value: string | undefined) => (value && isSafeColor(value) ? value : undefined);
  const { background, foreground, primary } = variant.colors;
  return (
    <span aria-hidden className="flex size-5 shrink-0 items-center justify-center gap-0.5 rounded-sm border" style={{ background: color(background) }}>
      <span className="size-1.5 rounded-full" style={{ background: color(foreground) }} />
      <span className="size-1.5 rounded-full" style={{ background: color(primary) }} />
    </span>
  );
}

/** An editor theme at a glance: its background with the text color and a few token colors. */
function EditorSwatch({ theme }: { theme: EditorThemeContribution }) {
  // Every color comes back as checked hex, so it's safe in a style attribute.
  const { background, foreground, accents } = editorSwatch(theme);
  return (
    <span aria-hidden className="flex h-5 w-10 shrink-0 items-center justify-center gap-0.5 rounded-sm border" style={{ background }}>
      {[foreground, ...accents].map((color, index) => (
        <span key={index} className="size-1.5 rounded-full" style={{ background: color }} />
      ))}
    </span>
  );
}
