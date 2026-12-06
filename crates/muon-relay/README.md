# muon-relay

Lets people reach a Muon host that can't accept connections, like a laptop at home. Hosts stay registered at the relay; clients connect to it, and it joins the two connections. It passes encrypted Chamber sessions along without being able to read them, logs no content and keeps nothing on disk.

```sh
cargo build --release -p muon-relay

# Facing the internet, with its own TLS:
muon-relay --public-url wss://relay.example.org \
  --tls-cert fullchain.pem --tls-key privkey.pem

# Behind a reverse proxy that handles TLS:
muon-relay --public-url wss://relay.example.org --listen 127.0.0.1:7392 --trust-forwarded
```

`muon-relay --help` lists the limits. [docs/multiplayer/relay.md](../../docs/multiplayer/relay.md) covers running it on a small VPS; the protocol is in [protocol.md](../../docs/multiplayer/protocol.md) §3.7 and §12.9.
