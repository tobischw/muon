// Splits a shell command line into the simple commands it runs, enough to say what it does. Not a
// shell: nothing is expanded, and what it can't follow stays a plain word. Pure.

/** One simple command: its words, and where it writes. */
export interface SimpleCommand {
  words: string[];
  /** Files its output goes to (`> out.txt`, `>> log`), in order. */
  writes: string[];
  /** A here-document or here-string feeds it (`python3 - <<'EOF'`). */
  fedText: boolean;
}

/** Commands joined by `|`. */
export type Pipeline = SimpleCommand[];

type Token = { kind: "word"; text: string } | { kind: "op"; op: string } | { kind: "redirect"; op: string };

/** Words that open or close shell syntax rather than run something: the commands inside still count. */
const LEADING_KEYWORDS = new Set(["if", "then", "else", "elif", "do", "while", "until", "!", "{"]);
/** Commands that are only syntax (`for x in …`, `done`, `fi`). */
const SYNTAX_ONLY = new Set(["for", "select", "case", "esac", "in", "done", "fi", "}", "function"]);

/** The pipelines of a command line, in order: `a && b; c | d` → [[a], [b], [c, d]]. */
export function pipelines(line: string): Pipeline[] {
  const result: Pipeline[] = [];
  let pipeline: Pipeline = [];
  let command: SimpleCommand = emptyCommand();
  let redirect: string | null = null;

  const endCommand = () => {
    const words = withoutKeywords(command.words);
    if (words.length > 0 && !SYNTAX_ONLY.has(words[0])) pipeline.push({ ...command, words });
    command = emptyCommand();
    redirect = null;
  };
  const endPipeline = () => {
    endCommand();
    if (pipeline.length > 0) result.push(pipeline);
    pipeline = [];
  };

  for (const token of tokens(line)) {
    if (token.kind === "redirect") {
      if (token.op.startsWith("<<")) command.fedText = true;
      redirect = token.op;
    } else if (token.kind === "word") {
      if (redirect === null) command.words.push(token.text);
      else if (/^&?>{1,2}\|?$/.test(redirect) && token.text !== "/dev/null") command.writes.push(token.text);
      redirect = null;
    } else if (token.op === "|" || token.op === "|&") {
      endCommand();
    } else {
      endPipeline();
    }
  }
  endPipeline();
  return result;
}

function emptyCommand(): SimpleCommand {
  return { words: [], writes: [], fedText: false };
}

function withoutKeywords(words: string[]): string[] {
  let start = 0;
  while (start < words.length && LEADING_KEYWORDS.has(words[start])) start++;
  return words.slice(start);
}

// ---- Tokens ------------------------------------------------------------------------------------

const OPERATORS = ["&&", "||", "|&", ";;", "|", ";", "&", "(", ")"];

/** Words, operators and redirections; here-document bodies and comments are skipped. */
function tokens(line: string): Token[] {
  const out: Token[] = [];
  /** Delimiters of here-documents whose bodies start on the next line. */
  const heredocs: string[] = [];
  let i = 0;
  while (i < line.length) {
    const c = line[i];
    if (c === "\n") {
      out.push({ kind: "op", op: ";" });
      i = heredocs.length > 0 ? skipHeredocs(line, i + 1, heredocs.splice(0)) : i + 1;
    } else if (c === " " || c === "\t" || c === "\r") {
      i++;
    } else if (c === "\\" && line[i + 1] === "\n") {
      i += 2;
    } else if (c === "#") {
      while (i < line.length && line[i] !== "\n") i++;
    } else if (startsRedirect(line, i)) {
      const { op, end, heredoc } = redirection(line, i);
      i = end;
      if (op === null) continue; // `2>&1`: only joins outputs
      out.push({ kind: "redirect", op });
      if (heredoc) {
        const delimiter = readWord(line, i);
        heredocs.push(delimiter.text);
        i = delimiter.end;
      }
    } else {
      const op = OPERATORS.find((o) => line.startsWith(o, i));
      if (op) {
        out.push({ kind: "op", op });
        i += op.length;
      } else {
        const word = readWord(line, skipSpaces(line, i));
        out.push({ kind: "word", text: word.text });
        i = Math.max(word.end, i + 1);
      }
    }
  }
  return out;
}

function skipSpaces(line: string, i: number): number {
  while (line[i] === " " || line[i] === "\t") i++;
  return i;
}

/** `>`, `2>`, `&>`, `<`… at `i`: digits only count when a redirection follows them. */
function startsRedirect(line: string, i: number): boolean {
  if (line.startsWith("&>", i)) return true;
  let j = i;
  while (/\d/.test(line[j] ?? "")) j++;
  return line[j] === ">" || line[j] === "<";
}

/**
 * The redirection at `i` and where it ends. `op` is null for one that only joins file descriptors
 * (`2>&1`, `>&2`); `heredoc` when a here-document's delimiter follows.
 */
function redirection(line: string, i: number): { op: string | null; end: number; heredoc: boolean } {
  let j = i;
  while (/\d/.test(line[j])) j++;
  const op = /^(?:&>>?|<<<|<<-?|<>|>>|>\||>&|<&|>|<)/.exec(line.slice(j))![0];
  j += op.length;
  if (op === ">&" || op === "<&") {
    const target = /^(?:\d+|-)/.exec(line.slice(j));
    if (target) return { op: null, end: j + target[0].length, heredoc: false };
    return { op: ">", end: j, heredoc: false };
  }
  const heredoc = op === "<<" || op === "<<-";
  return { op, end: skipSpaces(line, j), heredoc };
}

/** Skips the bodies of `delimiters`' here-documents, starting at `i`; returns where parsing resumes. */
function skipHeredocs(line: string, i: number, delimiters: string[]): number {
  for (const delimiter of delimiters) {
    while (i < line.length) {
      const end = line.indexOf("\n", i);
      const body = line.slice(i, end === -1 ? line.length : end);
      i = end === -1 ? line.length : end + 1;
      if (body.trim() === delimiter) break;
    }
  }
  return i;
}

const WORD_END = /[\s;&|()<>]/;

/** One word from `i`, unquoted: `'a b'` → `a b`. Substitutions (`$(…)`, backticks) stay as written. */
function readWord(line: string, i: number): { text: string; end: number } {
  let text = "";
  while (i < line.length && !WORD_END.test(line[i])) {
    const c = line[i];
    if (c === "'") {
      const close = closing(line, i + 1, "'");
      text += line.slice(i + 1, close);
      i = close + 1;
    } else if (c === '"') {
      i++;
      while (i < line.length && line[i] !== '"') {
        if (line[i] === "\\" && i + 1 < line.length) i++;
        text += line[i++];
      }
      i++;
    } else if (c === "\\" && i + 1 < line.length) {
      text += line[i + 1];
      i += 2;
    } else if (c === "$" && line[i + 1] === "(") {
      const close = matchingParen(line, i + 1);
      text += line.slice(i, close + 1);
      i = close + 1;
    } else if (c === "`") {
      const close = closing(line, i + 1, "`");
      text += line.slice(i, close + 1);
      i = close + 1;
    } else {
      text += c;
      i++;
    }
  }
  return { text, end: i };
}

/** Where `quote` closes from `i`: the end of the line when it never does. */
function closing(line: string, i: number, quote: string): number {
  const at = line.indexOf(quote, i);
  return at === -1 ? line.length : at;
}

function matchingParen(line: string, open: number): number {
  let depth = 0;
  for (let i = open; i < line.length; i++) {
    if (line[i] === "(") depth++;
    else if (line[i] === ")" && --depth === 0) return i;
  }
  return line.length;
}
