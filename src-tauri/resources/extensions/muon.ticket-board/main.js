// Ticket board's background page: registers "Open board", which shows the board on the thread in front.
// The SDK sits two folders up: muon-ext://localhost/_sdk/.
import { muon } from "../../_sdk/muon.js";

await muon.ready;
muon.commands.register(
  { id: "openBoard", title: "Open board", category: "Board", icon: "lucide:square-kanban", when: "thread" },
  () => muon.ui.openPanel("board", { show: "thread" }),
);
