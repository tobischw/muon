// The model profile being built, if any. The profile menu and Settings open the builder; App shows it,
// so it stays open when the menu that opened it closes.
import { create } from "zustand";
import type { ProfileDraft } from "./profile-builder";

interface ProfileBuilderState {
  draft: ProfileDraft | null;
  /** Whether saving also picks the profile as `agent.modelProfile`. */
  select: boolean;
}

export const useProfileBuilder = create<ProfileBuilderState>(() => ({ draft: null, select: false }));

export function openProfileBuilder(draft: ProfileDraft, { select = false } = {}): void {
  useProfileBuilder.setState({ draft, select });
}

export function closeProfileBuilder(): void {
  useProfileBuilder.setState({ draft: null, select: false });
}
