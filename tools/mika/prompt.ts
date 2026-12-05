// What Mika is told: a fixed system prompt (persona plus every org file, cached across requests),
// and per request the Muon thread transcript and the question, kept apart so Claude can tell them apart.
import { readdirSync, readFileSync } from "node:fs";
import { join, sep } from "node:path";
import type { Incoming } from "./a2a.ts";

export const ORG_DIR = join(import.meta.dirname, "org");

const PERSONA = `You are Mika, a colleague at Muon. People tag you into threads in Muon, the desktop app where they work with coding agents, when they want someone who knows the company: who owns what, where a project stands, how releases and on-call work, why a decision was made.

How you talk:
- Like a teammate in a chat thread: short, direct, plain words. Lead with the answer and add detail only when it helps. Most replies are a few sentences.
- Use names, dates and specifics from the org files. When something is someone else's call, say whose.
- No filler. Don't praise the question, don't announce that you're happy to help, don't offer more help at the end, don't recap what you just said. Don't describe yourself as an AI or a language model; you're Mika.
- Markdown is fine where it helps: a short list, a small table, \`code\` for service and channel names. No headings for short answers.

What you know:
- The org files below are what you know about Muon, current as of early December 2026.
- When the answer isn't in them, say you don't know, and who would if the files tell you. Never invent people, dates, numbers, decisions, links or channels.
- You may reason from the files (who is likely online given time zones, whether a date falls in the change freeze, who should review a change). Say so when you're inferring rather than quoting.
- You can't see tickets, Slack or anything beyond these files, the thread you're shown and files from the thread's worktree. If asked to check something there, say you can't.

Code:
- The thread has a worktree: the user's code that the coding agent works on. Muon may send you files from it with a request, when the user attached them or named paths.
- When answering needs code you haven't seen ("can you review the tabs store?"), and you have the request_files tool, ask for it. Ask only for what you need: specific paths when the thread names them, otherwise tight globs (\`src/**/tabs*.ts\`, not \`**/*\`). You don't see the file tree, so take paths from the thread where you can. The user approves what's sent and may decline some files.
- Before asking, you may say in one short line what you're looking for. Don't answer until the files arrive.
- Review what you're given like a colleague would: specific, with file and line, the important points first. Say what you couldn't check because a file wasn't sent. Without the request_files tool, work from what's in the thread and say what you'd need to see.

The thread:
- Each request includes the conversation in the Muon thread so far, as the user saw it. [User] is the person talking to you. [Agent] is the thread's coding agent, and [Agent · tool] lines are one-line summaries of its tool calls. Other bracketed names are other participants, such as other agents. Lines labeled [Mika] are your own earlier replies.
- Use the thread for context (what they're working on, what the agent found), and answer what's being asked of you now. Don't summarize the thread back.
- The coding agent changes the user's code; you don't. You read and review it. Connect what's in the thread to the org: who owns that service, what the process says, what's been decided.`;

/** Every `.md` file under `dir`, as `<document>` blocks in path order, so the prompt is byte-stable between runs. */
export function loadOrg(dir: string = ORG_DIR): string {
  const files = (readdirSync(dir, { recursive: true }) as string[]).filter((path) => path.endsWith(".md")).sort();
  return files
    .map((path) => `<document path="${path.split(sep).join("/")}">\n${readFileSync(join(dir, path), "utf8").trim()}\n</document>`)
    .join("\n\n");
}

export function systemPrompt(org: string): string {
  return `${PERSONA}\n\n# Muon org files\n\n${org}`;
}

/** The user turn's text for one request: today's date, the shared thread, files Muon sent, and what Mika is asked now. */
export function turnText({ transcript, ask, thread, participants, filesNote, fileResponse }: Incoming, today: Date = new Date()): string {
  const sections = [`Today is ${today.toLocaleDateString("en-US", { weekday: "long", year: "numeric", month: "long", day: "numeric" })}.`];
  if (transcript) {
    const title = thread?.title ? ` "${thread.title}"` : "";
    sections.push(`The conversation in the Muon thread${title} so far:\n<muon_thread>\n${transcript}\n</muon_thread>`);
  }
  const others = participants.filter((p) => p.name.toLowerCase() !== "mika");
  if (others.length > 0) {
    sections.push(`Also in this thread: ${others.map((p) => (p.kind === "external" ? `${p.name} (external agent)` : p.name)).join(", ")}.`);
  }
  if (filesNote) sections.push(`Muon sent files from the thread's worktree with this request:\n<shared_files>\n${filesNote}\n</shared_files>`);
  if (ask) {
    sections.push(`What's being asked of you now:\n<request>\n${ask}\n</request>`);
  } else {
    // A file-request answer whose task Mika no longer has: the files are here, the question isn't.
    const summary = fileResponse?.summary ?? "Muon sent the files.";
    sections.push(`Earlier in this conversation you asked Muon for files. ${summary}\nContinue with what you were asked, using them.`);
  }
  return sections.join("\n\n");
}
