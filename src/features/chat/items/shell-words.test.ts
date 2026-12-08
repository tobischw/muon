import { describe, expect, it } from "vitest";
import { pipelines } from "./shell-words";

const words = (line: string) => pipelines(line).map((pipeline) => pipeline.map((command) => command.words));

describe("pipelines", () => {
  it("splits chains and pipes", () => {
    expect(words("a 1 && b; c | d || e & f")).toEqual([[["a", "1"]], [["b"]], [["c"], ["d"]], [["e"]], [["f"]]]);
    expect(words("a\nb")).toEqual([[["a"]], [["b"]]]);
  });

  it("unquotes words and keeps operators inside quotes", () => {
    expect(words(`git commit -m "fix: a && b" && echo 'x | y'`)).toEqual([[["git", "commit", "-m", "fix: a && b"]], [["echo", "x | y"]]]);
    expect(words(`echo "say \\"hi\\"" a\\ b`)).toEqual([[["echo", 'say "hi"', "a b"]]]);
    expect(words("echo $(git rev-parse HEAD) `date`")).toEqual([[["echo", "$(git rev-parse HEAD)", "`date`"]]]);
  });

  it("records where output goes and drops joined descriptors", () => {
    const [[command]] = pipelines("cmd > out.txt 2>&1 2>/dev/null >> log");
    expect(command).toEqual({ words: ["cmd"], writes: ["out.txt", "log"], fedText: false });
    expect(pipelines("echo hi>a.txt")[0][0].writes).toEqual(["a.txt"]);
    expect(words("sleep 2")).toEqual([[["sleep", "2"]]]);
  });

  it("skips here-document bodies and comments", () => {
    const line = "cat <<'EOF' > a.md\n# Title\nrm -rf / && echo no\nEOF\nls # list\n";
    const commands = pipelines(line).flat();
    expect(commands.map((c) => c.words)).toEqual([["cat"], ["ls"]]);
    expect(commands[0]).toMatchObject({ writes: ["a.md"], fedText: true });
  });

  it("leaves shell syntax out but keeps the commands inside", () => {
    expect(words("for f in *.ts; do wc -l $f; done")).toEqual([[["wc", "-l", "$f"]]]);
    expect(words("if [ -f a ]; then cat a; else echo none; fi")).toEqual([[["[", "-f", "a", "]"]], [["cat", "a"]], [["echo", "none"]]]);
    expect(words("(cd app && make)")).toEqual([[["cd", "app"]], [["make"]]]);
  });
});
