// A small syntax tokenizer for the SDK's code view: comments, strings, numbers, keywords and
// punctuation, which is all the quiet grayscale styling distinguishes. Not a parser; unknown
// languages still get strings, numbers and C-style comments.

export type TokenKind = "keyword" | "comment" | "string" | "number" | "punct" | "text";

export interface Token {
  kind: TokenKind;
  text: string;
}

interface Grammar {
  keywords: ReadonlySet<string>;
  /** Starts a comment that runs to the end of the line. */
  lineComment: readonly string[];
  block: boolean;
  /** Backtick strings may span lines. */
  backtick: boolean;
}

const words = (list: string) => new Set(list.split(" "));

const JS = words(
  "as async await break case catch class const continue debugger default delete do else enum export extends false finally for from function if implements import in instanceof interface let new null of private protected public readonly return satisfies static super switch this throw true try type typeof undefined var void while with yield",
);
const RUST = words(
  "as async await break const continue crate dyn else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while",
);
const PYTHON = words(
  "and as assert async await break class continue def del elif else except False finally for from global if import in is lambda None nonlocal not or pass raise return True try while with yield",
);
const GO = words(
  "break case chan const continue default defer else fallthrough false for func go goto if import interface map nil package range return select struct switch true type var",
);
const SHELL = words("case do done elif else esac export fi for function if in local return then until while");
const NONE = new Set<string>();

const c = (keywords: ReadonlySet<string>, backtick = false): Grammar => ({ keywords, lineComment: ["//"], block: true, backtick });
const hash = (keywords: ReadonlySet<string>): Grammar => ({ keywords, lineComment: ["#"], block: false, backtick: false });

const GRAMMARS: Record<string, Grammar> = {
  js: c(JS, true),
  ts: c(JS, true),
  rust: c(RUST),
  go: c(GO, true),
  python: hash(PYTHON),
  shell: hash(SHELL),
  yaml: hash(NONE),
  toml: hash(NONE),
  css: { keywords: NONE, lineComment: [], block: true, backtick: false },
  json: { keywords: words("true false null"), lineComment: [], block: false, backtick: false },
};

const ALIASES: Record<string, string> = {
  javascript: "js", jsx: "js", mjs: "js", cjs: "js", typescript: "ts", tsx: "ts", rs: "rust", py: "python",
  sh: "shell", bash: "shell", zsh: "shell", yml: "yaml", jsonc: "json",
};

function grammarFor(language: string | null | undefined): Grammar {
  const key = (language ?? "").trim().toLowerCase();
  return GRAMMARS[ALIASES[key] ?? key] ?? c(NONE);
}

const PUNCT = /[{}()[\];,.:<>=+\-*/%!&|^~?@]/;
const WORD = /[A-Za-z_$][\w$]*/y;
const NUMBER = /(?:0[xX][\da-fA-F_]+|0[bB][01_]+|\d[\d_]*(?:\.\d[\d_]*)?(?:[eE][+-]?\d+)?)[a-zA-Z\d]*/y;

/** Tokens for the whole text, in order; joined back together they give the text unchanged. */
export function tokenize(code: string, language?: string | null): Token[] {
  const grammar = grammarFor(language);
  const tokens: Token[] = [];
  const push = (kind: TokenKind, text: string) => {
    const last = tokens[tokens.length - 1];
    if (last && last.kind === kind) last.text += text;
    else tokens.push({ kind, text });
  };

  const rest = (marker: string, at: number) => code.startsWith(marker, at);
  let i = 0;
  while (i < code.length) {
    const ch = code[i];

    const line = grammar.lineComment.find((marker) => rest(marker, i));
    if (line) {
      const end = code.indexOf("\n", i);
      const stop = end === -1 ? code.length : end;
      push("comment", code.slice(i, stop));
      i = stop;
      continue;
    }
    if (grammar.block && rest("/*", i)) {
      const end = code.indexOf("*/", i + 2);
      const stop = end === -1 ? code.length : end + 2;
      push("comment", code.slice(i, stop));
      i = stop;
      continue;
    }
    if (ch === '"' || ch === "'" || (ch === "`" && grammar.backtick)) {
      const stop = stringEnd(code, i, ch, ch === "`");
      push("string", code.slice(i, stop));
      i = stop;
      continue;
    }
    if (/\d/.test(ch)) {
      NUMBER.lastIndex = i;
      const match = NUMBER.exec(code);
      if (match) {
        push("number", match[0]);
        i += match[0].length;
        continue;
      }
    }
    WORD.lastIndex = i;
    const word = WORD.exec(code);
    if (word) {
      push(grammar.keywords.has(word[0]) ? "keyword" : "text", word[0]);
      i += word[0].length;
      continue;
    }
    push(PUNCT.test(ch) ? "punct" : "text", ch);
    i += 1;
  }
  return tokens;
}

/** The index just past a string that opens at `start`; plain strings end at a newline. */
function stringEnd(code: string, start: number, quote: string, multiline: boolean): number {
  for (let i = start + 1; i < code.length; i++) {
    const ch = code[i];
    if (ch === "\\") i += 1;
    else if (ch === quote) return i + 1;
    else if (ch === "\n" && !multiline) return i;
  }
  return code.length;
}

/** The tokens split into lines (without the newlines), for a line-numbered view. */
export function tokenLines(code: string, language?: string | null): Token[][] {
  const lines: Token[][] = [[]];
  for (const token of tokenize(code.replace(/\r\n?/g, "\n").replace(/\n$/, ""), language)) {
    token.text.split("\n").forEach((part, index) => {
      if (index > 0) lines.push([]);
      if (part) lines[lines.length - 1].push({ kind: token.kind, text: part });
    });
  }
  return lines;
}
