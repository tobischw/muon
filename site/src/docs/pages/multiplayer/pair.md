# Pair with a friend

A friend joins a project on your Mac from their own Muon. They follow your threads live and message your agents. Commands run on your Mac, and their turns use their own model key.

## 1. Make sure they can reach you

- **Tailscale** is easiest. Put both Macs on one [tailnet](https://tailscale.com), or share your Mac with them from Tailscale's admin console.
- **A relay** works when they can't join your tailnet. See [Running a relay](/docs/multiplayer/relays).

The same Wi-Fi isn't enough: Muon won't send a session over a plain local address, so use Tailscale in the same room too. See [Reaching your Mac](/docs/multiplayer/reaching).

## 2. Share

1. Right-click the project's tab → **Share…**
2. Type their name, like "Ana".
3. Pick **Pair with someone**: one person, for a day, on their own keys. Commands wait for you.
4. Click **Copy link** and send it privately, or **Show code** to read a code out loud.

## 3. Let them in

Ana opens the link and clicks **Join** ([what she sees](/docs/multiplayer/joining)). A toast says "Ana wants to join shop-app as Collaborator", with a six-digit code. Ask her to read hers. If it matches, click **Let in**. If not, click **Deny**.

## What you'll see

- Ana's avatar in the title bar and on the threads she's in. Hover it to see what she's looking at.
- Her messages in the transcript, under her name.
- Commands her turns want to run, waiting for your **Allow once** or **Deny**.
- Who's here, and open invites, in the **Multiplayer** panel.

## Whose keys pay

Ana's own. She needs a provider key to send, but can watch without one. To pay for her turns, click **Adjust** when you first share and set **Turns use** to **This Mac's keys**. See [Whose keys pay](/docs/multiplayer/keys).

## Stop sharing

Choose **Stop sharing…** from the menu beside **Share** in the title bar. Ana is disconnected at once and open invites are revoked; she stays a member, so sharing again brings her back. To end just her access, hover her avatar and choose **Remove from project**; **Disconnect** only closes her connection. See [Disconnect, remove or stop sharing](/docs/multiplayer/sharing#disconnect-remove-or-stop-sharing).

While your Mac sleeps or Muon is closed, the project is offline for her.
