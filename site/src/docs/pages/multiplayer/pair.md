# Pair with a friend

A friend joins a project on your Mac from their own Muon. They follow your threads live and message your agents. Commands run on your Mac, and their turns use their own model key.

## 1. Make sure they can reach you

Pick whichever fits:

- **The same network,** like one Wi-Fi at home or in the office, needs nothing set up. While you share, your Mac listens on its local network address too, and invites carry it. If the macOS firewall is on, it asks once whether Muon may accept incoming connections: click **Allow**.
- **Tailscale** works wherever you both are. Put both Macs on one [tailnet](https://tailscale.com), or share your Mac with them from Tailscale's admin console. Invites then carry your Mac's Tailscale address.
- **A relay** works when they can't join your tailnet. [Run one](/docs/multiplayer/relays) and add it in **Settings → Multiplayer → Relays** before you share.
- **An SSH tunnel** works for a quick test with someone who can log in to your Mac: `ssh -N -L 7391:127.0.0.1:7391 you@your-mac`.

Ana's Muon tries Tailscale and relays first, since they keep working when either of you changes networks, then the local network. Each way is encrypted end to end and checked against your Mac's key from the invite, so nobody else on the Wi-Fi can read the session or pose as your Mac. On a network you don't trust, like a café's, turn off **Settings → Multiplayer → Same network**.

The Share dialog says which of these work. Ana can reach you only while Muon is open. While she's connected, or agents are working in what you share, Muon keeps your Mac from going to sleep; the display still turns off. To allow sleep, turn off **Settings → Multiplayer → Keep awake while shared**.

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

Choose **Stop sharing…** beside **Share** in the title bar. Ana is disconnected and open invites are revoked, but she stays a member for next time. To end just her access, hover her avatar and choose **Remove from project**. See [Disconnect, remove or stop sharing](/docs/multiplayer/sharing#disconnect-remove-or-stop-sharing).
