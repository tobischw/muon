// When a message or thought happened, for its right-click menu. Pure.

/** "Sent today at 10:42", "Sent yesterday at 18:05", "Sent Mon, Dec 1 at 09:12", with the year once it differs. */
export function timeLabel(verb: string, at: number, now: number = Date.now(), locale?: string): string {
  const date = new Date(at);
  const time = date.toLocaleTimeString(locale, { hour: "numeric", minute: "2-digit" });
  const days = dayNumber(now) - dayNumber(at);
  if (days === 0) return `${verb} today at ${time}`;
  if (days === 1) return `${verb} yesterday at ${time}`;
  const sameYear = date.getFullYear() === new Date(now).getFullYear();
  const day = date.toLocaleDateString(locale, { weekday: "short", month: "short", day: "numeric", year: sameYear ? undefined : "numeric" });
  return `${verb} ${day} at ${time}`;
}

/** Days since the epoch in local time, so "today" follows the user's clock. */
function dayNumber(ms: number): number {
  const d = new Date(ms);
  return Math.floor(new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime() / 86_400_000);
}
