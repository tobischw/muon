// The prompt commands a composer offers after `/`, for its thread (or none, for a new one).
import { useMemo } from "react";
import type { SlashOption } from "@/features/skills/slash";
import type { AgentState } from "@/store/agents";
import { useExtensions } from "../store";
import { slashCommandOptions } from "./prompts";
import { useWhenContext } from "./use-when-context";

const NO_COMMANDS: readonly never[] = [];

export function useSlashCommands(agent: AgentState | null): readonly SlashOption[] {
  const commands = useExtensions((s) => s.contributions?.commands ?? NO_COMMANDS);
  const context = useWhenContext(agent);
  const title = agent?.info.title ?? null;
  return useMemo(() => slashCommandOptions(commands, context, title), [commands, context, title]);
}
