# STAR/PORT workspace connections

STAR/PORT uses Iroh over direct QUIC. The host runs STAR/FLUX and owns the PTYs,
project files, Git operations and app processes. Only the presentation stream
crosses the connection. This owner pilot supports explicit private IPv4 and
loopback addresses. There is no public discovery, relay, automatic trust import
or background listener. The two endpoints get new identities at startup.

**Only approve a device you control.** An interactive workspace can run a shell
as the host account. The grant covers the workspace UI and the account access
available through it. It does not isolate individual projects.

## Connect

Build the sibling STAR/PORT checkout using `nix-build default.nix -A starportd`.
Put its output bin directory on PATH on both machines. Use the current STAR/FLUX
build. Both users need a private `XDG_RUNTIME_DIR`.

1. On the host, find a saved workspace with `starflux --sessions`. Run
   `starflux --workspace WORKSPACE --share-view HOST_IP`. The host starts or
   reuses a durable controller and prints its endpoint ID. Local windows stay open.
2. On the viewing machine, run
   `starportd flux-client LOCAL_IP HOST_IP HOST_ID`. It prints a client ID.
   Compare both full endpoint IDs over a trusted channel.
3. Type `allow CLIENT_ID` in the host service. Type `attach` in the client.
4. Once approved, run `starflux --peer HOST_ID` in a terminal. Or choose
   **STAR/PORT** in the project menu and select the approved connection.
   That menu uses the STAR/PORT terminal executable. The native Wayland
   viewer accepts `starflux-native --peer HOST_ID --session WORKSPACE`.
5. Close the viewer or type `revoke` on the host. Repeat steps 3–4 for a new
   attachment. Type `quit` at an idle endpoint to end the service.

Each grant permits one attachment and expires after 60 seconds. The client waits up to 60 seconds for the
viewer. A controller replacement requires restarting the host service. A network
failure requires a new grant. Terminal processes stay on their host.
Keep old SSH configuration files for reference. Legacy remote entries are
offline and are never interpreted as local directories or trusted peers.

## Loopback verification

Use the two projects' locked builds. From STAR/FLUX run

```sh
nix build --no-update-lock-file .#starflux
nix develop --no-update-lock-file -c python3 -IB scripts/test-folders.py result/bin/starflux ../starport/result/bin/starportd
```

This checks denial, one-use grants, two live scenes, revocation and reattachment
with a disposable workspace. It does not qualify a physical LAN or WAN.
