// Menu entries for a worktree file: talk about it, and discard what a conversation changed.
import { MessageSquarePlus, MessagesSquare, Undo2 } from "lucide-react";
import type { AgentId } from "@/lib/protocol";
import type { MenuGroup } from "@/lib/menu";
import { selectIsFocusFile } from "@/store/agents";
import { useAgents } from "@/store/agents-store";
import { chatAboutFile, requestDiscardFile } from "./actions";

/** "Chat about this file" (a new thread) and "Ask this thread about it". */
export function fileChatItems(agentId: AgentId, path: string): MenuGroup {
  return [
    { label: "Chat about this file", icon: MessageSquarePlus, onSelect: () => chatAboutFile(agentId, path, "newThread") },
    { label: "Ask this thread about it", icon: MessagesSquare, onSelect: () => chatAboutFile(agentId, path, "thread") },
  ];
}

/** "Discard changes…", for a file with changes or one a conversation is about. */
export function discardItem(agentId: AgentId, path: string, changed: boolean): MenuGroup {
  const state = useAgents.getState();
  const rootId = state.agents[agentId]?.info.rootId ?? agentId;
  const show = changed || selectIsFocusFile(state, rootId, path);
  return [show && { label: "Discard changes…", icon: Undo2, destructive: true, onSelect: () => requestDiscardFile(agentId, path) }];
}
