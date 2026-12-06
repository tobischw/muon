# Artifacts

Artifacts are files an agent makes for you rather than for the project: plans, reports, diagrams, mockups and screenshots. They stay with the thread and are never committed.

## Where they come from

Agents write artifacts when the result is something to read or look at, not code: "write up the options as a report", "sketch the new settings page". With **Settings → Agents + Models → Visual progress** on, agents also screenshot what they build at milestones and when they finish, and look at the screenshots to check their work. Those are saved as artifacts too.

They're stored in `~/.muon/threads/<thread>/artifacts/`. An artifact shows the badge **Artifact**: "Session artifact · not saved to your project".

## Opening them

- The **Artifacts** panel lists the thread's artifacts, as a **List** or a **Gallery**.
- A single click opens one in a preview tab, which the next one replaces.
- Right-click for **Open**, **Open to the side**, **Open in new tab**, **Copy path** and **Delete…**, or drag one into the dock.

Markdown, images, HTML pages and Mermaid diagrams open in viewers. Mermaid diagrams also render right in the transcript.

To keep an artifact in your project, ask the agent to copy it there.
