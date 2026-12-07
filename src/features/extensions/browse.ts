// "Browse skills" from the Skills panel: the Marketplace, listing only extensions that add skills.
import { browseContributions } from "./view";

export function browseSkills(): void {
  browseContributions("skills");
}
