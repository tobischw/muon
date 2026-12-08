import { useState } from "react";
import { Composer } from "@/features/chat/Composer";
import type { SendAction } from "@/features/chat/send-mode";
import { newThreadMentions } from "@/features/external/composer-mentions";
import { useMentionableAgents } from "@/features/external/store";
import { useOfferedSkills } from "@/features/skills/use-slash-menu";
import { useSlashCommands } from "@/features/extensions/contributions/use-slash-commands";
import { openProjectThread } from "@/features/workspace/open";
import type { AgentOptions, AttachmentUpload } from "@/lib/protocol";
import { useWorkspace } from "@/store/workspace";
import { NEW_PROJECT_ATTACH_KEY } from "./attach-key";
import { FolderNameField } from "./FolderNameField";
import { folderNameFrom } from "./folder-name";

interface NewProjectComposerProps {
  options: AgentOptions;
  onOptionsChange: (options: AgentOptions) => void;
  draft: string;
  onDraftChange: (draft: string) => void;
  placeholder: string;
  large?: boolean;
  /** Runs once the project exists, just before its tab opens. */
  onCreated?: () => void;
}

/**
 * The composer, creating a project from the prompt instead of a thread. The prompt may @-mention
 * the external agents available everywhere: a project that doesn't exist yet has no settings of its own.
 * Files attach under `NEW_PROJECT_ATTACH_KEY`; wrap it in a `FileDropZone` with that key to take drops.
 */
export function NewProjectComposer({ options, draft, onCreated, ...rest }: NewProjectComposerProps) {
  const createProject = useWorkspace((s) => s.createProject);
  const [name, setName] = useState("");
  const externalAgents = useMentionableAgents(null);
  // A project that doesn't exist yet starts with the user's own skills and the extensions'.
  const skills = useOfferedSkills(null);
  const slashCommands = useSlashCommands(null);

  const create = async (prompt: string, _action: SendAction, attachments: AttachmentUpload[], shareWith: string[]) => {
    const { project, threadId } = await createProject(prompt, options, name.trim() || null, shareWith, attachments);
    onCreated?.();
    openProjectThread(project.id, threadId);
  };

  return (
    <Composer
      {...rest}
      options={options}
      draft={draft}
      onSend={create}
      attachKey={NEW_PROJECT_ATTACH_KEY}
      submitLabel="Create project"
      errorTitle="Couldn't create project"
      mentions={newThreadMentions(externalAgents)}
      skills={skills}
      slashCommands={slashCommands}
      accessory={<FolderNameField value={name} onChange={setName} placeholder={folderNameFrom(draft) || "folder-name"} />}
    />
  );
}
