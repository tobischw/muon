import { describe, expect, it } from "vitest";
import { splitSkillFile } from "./skill-file";

describe("splitSkillFile", () => {
  it("splits the frontmatter from the instructions", () => {
    const text = "---\nname: deploy\ndescription: Ship it\n---\n\n# Deploy\n\nSteps.\n";
    expect(splitSkillFile(text)).toEqual({ front: "name: deploy\ndescription: Ship it", body: "# Deploy\n\nSteps.\n" });
  });

  it("keeps a file without frontmatter whole", () => {
    expect(splitSkillFile("# Notes\n---\nmore")).toEqual({ front: "", body: "# Notes\n---\nmore" });
    expect(splitSkillFile("---\nname: x\nno end")).toEqual({ front: "", body: "---\nname: x\nno end" });
  });

  it("allows a file that ends right after the frontmatter", () => {
    expect(splitSkillFile("---\nname: x\n---")).toEqual({ front: "name: x", body: "" });
  });
});
