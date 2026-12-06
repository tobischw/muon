# Whose keys pay

A shared project runs its turns in one of two ways. You choose under **Turns use** in the Share dialog the first time you share.

| | Each person's own account | This Mac's keys |
|---|---|---|
| Who calls the model | The Muon of whoever sent the message | The host |
| Whose key pays | Theirs | The host's |
| Limits | Each person's own | A daily budget per person |
| Members need a provider key | To send messages | No |
| Default for | Sharing from a Mac | Runners |

Either way, files, commands and tests run on the host.

## Each person's own account

This is the default when you share from your Mac. When Ana messages an agent, her Muon calls the model with her key, and every tool the agent uses runs on your Mac. The model picker shows each person their own models, so people in one thread can use different ones. Each turn's card says which model ran it.

When someone hits their own provider's spending limit, their turn pauses: "Paused · your limit for today is used up".

## This Mac's keys

The host pays for everyone's turns, under a budget: $5 per person per day by default (**Settings → Multiplayer → Daily budget per person**, for newly shared projects). The owner has no budget.

- When someone's budget is used up, new messages are refused with "Your daily budget here is used up".
- A turn that runs out waits: "Waiting: Ana's daily budget is used up". It continues the next day.
- Budgets count per UTC day.

## Keys never travel

Whichever mode, no provider key crosses the network. In the first mode, your key stays in your Muon and only model replies and tool calls go to the host. In the second, the host's keys stay on the host. Processes agents start never get keys in their environment.

> Not yet: choosing particular people whose turns the owner pays for, in a project where everyone else pays their own. The engine supports it, but there's no switch for it yet. See the [Roadmap](/docs/multiplayer/roadmap).
