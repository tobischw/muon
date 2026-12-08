# Building

Muon's defaults for how agents build web interfaces and how they write.

## Web UI skill

The `web-ui` skill gives agents defaults for a web interface:

| Topic | Default |
|---|---|
| Stack | React with TypeScript, Tailwind CSS, shadcn/ui, lucide icons, Vite (or Next.js when the app needs a server) |
| Look | A neutral palette, color only for meaning, a 4px grid, light and dark mode, every state designed |
| Forms | One column, labels above fields, specific validation messages, buttons that name the action |
| Copy | Short, specific and plain |

Agents load the skill when they build or change a web interface: an instruction from this extension tells threads and subagents to (`instructions/web-ui.md`), so turning Building off removes both. If the project has its own stack or design system, the agent uses that instead. Before the agent says it is done, the skill tells it to take screenshots in light and dark mode.

## Plain writing style

The **Plain** writing style is Simplified Technical English (ASD-STE100): short sentences, one meaning for each word, and the active voice. It also removes the usual signs of text that an AI wrote. Muon gives the style to every agent. It applies to replies, code comments, commit messages, docs and the text in what the agent builds.

Plain is the default value of `building.writingStyle`. To change it, open Settings → Building → Writing style. Select **None** to give agents no writing style. Other extensions can add more styles.
