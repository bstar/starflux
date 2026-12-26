# Portfolio handoff

**Saved pilot handoff.** The user explicitly wants this context retained across conversations. Every fresh portfolio thread must delegate to STAR/FLUX to retrieve `docs/development/portfolio-brief.md` before continuing. All four projects are already registered.

## Current portfolio handoff

**Guest filters and Sky, December 22, 2026.** Use the [fresh preparation guide](prepare-preview.md).
Keep existing slots, receipts, mappings and matching controls together.
Never repin from a prepared tree or overwrite an edited pair.

The original EVE source and handoff agree on 42 paths. Ten changed, 31
matched and only `android/app/src/main/res/raw/calendar.json` was added.
It matches the fixed Git base’s `ios/App/PreviewFixtures/sky.getRetrogradeCalendar.json`
byte for byte. Reversing the digest changes and removing that entry
reproduced the trusted checker, transaction, raw JSON, compact receipt
and workspace hashes. Checker and transaction logic are unchanged.
The 35 Android pins match the transaction, with seven workspace overlays.

| Reviewed input | SHA-256 |
| --- | --- |
| Original checker | `0b6c99b4dbc8b180049cbede9323defceb97e7504b06aaf20c1a24b658936d57` |
| Transaction | `0d58b72c19516edd20d641e95262a1555801755b20c9d8e848d4535b3addf444` |
| Calendar | `cba01fc39fb54d188fcb1ed82d1f87dda997a043dfa86ba54f41c4dec9d43b0a` |
| Raw JSON with LF | `660884efd8ee6f25021809d036bfe9082ee97692fb48e7ebdabb9da1ad55cab6` |
| Compact receipt | `60ca9fa7da421e2ba1e799ad2a8eccc63ef536dc9931b1b27093788beffa8ac5` |
| 136-file workspace | `3c2134936828eba5170caafbf1fb704fc47507ba8568e57382f2ea7c8adc0072` |
| FLUX source manifest | `4d7d92b84dc190a0f09a42518083cb94c155ba982489f1f6e4f74140060190d6` |

Guest coverage includes clearing search while keeping Love selected and
returning from Harry with both filters. Sky separates shadow selection,
date rows and access to full cycles. The 2026 sample has eight planet rows,
16 windows and 13 date rows. Missing full cycles remain unavailable.
Check touch targets, scrolling, motion, large type, TalkBack, Back and
recreation on an authorized device. EVE reports 22 JVM model tests passed.

**Guided Android setup, December 22, 2026.** On godvii disconnect viewers
and open **two private local development terminals in the same prepared
slot**. Disable history in the second. In the first, without inherited
approval, run `starflux-android setup` and type `private flux-a` or
`private flux-b` as prompted. Read the entire guide and pinned terms.
Stop if anything is missing, unacceptable or uncertain.

For a new stopped slot type `fresh`. Only after personal approval, manually
type each displayed command in the second terminal with its one-shot
`EVE_ANDROID_LICENSE_ACCEPTED=1` prefix. Never export or save it.
Run `starflux-android versions`, report `versions done` in the first terminal,
then type `show provision` only if still stopped and unprovisioned.
Run `starflux-android provision`, report `provision done`, then run
`starflux-android state` and report `state done`. Report completion only
after exit zero. The first two commands may download dependencies.
Inspect failures before typing `retry <step>`. Enter cancels the checklist
and leaves independent commands alone.

On a known provisioned stopped slot rerun setup, repeat private confirmation
and review, then choose `ready` for only the offline state step. Existing
data blocks `fresh` and cannot prove readiness. The checklist cannot verify
viewers or another terminal’s exit status. It grants no approval and starts
no action. See [guided setup](prepare-preview.md#guided-android-setup).

**Earlier setup verification.** The previous pair passed simulated PTY
checks for cancellation, retry, ready and dispatch. The current offline
replay is recorded below. No approval or device state carries over.

**Android instrumentation pass checks, December 22, 2026.** Prepare a fresh
pair and preserve edited slots. No approval carries over from review, desktop
startup, another action or another slot. Follow the [manual dispatch guide](prepare-preview.md#one-action-android-preview).
Forward only the requested `instrument` or `cold` action to a separate manual
emulator in its own prepared slot. A matching summary alone cannot pass.
Require successful adb exit, one exact count, final code `-1` and distinct
successful results for every selected test.

The selected classes contain 13 GuestTest and six WireTest methods.
Cold runs the existing fresh gate and one ColdStartTest method.
All four selectors matched the source. The parser accepted four complete
simulated transcripts and rejected 28 invalid ones. Actual runner output
and device behavior await an approved run.

**Guest compatibility and advisor reviews.** Astrology reads distinguish absent, empty and failed data and retain supplied
dates. Only Harry has a matching profile. You → Review example uses Swift’s
`adv1` fixture. Repeated results exercise deduplication and provide no
evidence of another page or Harry feedback. The review payload lives in
Kotlin. The 36 generated fixtures and two profile variants are instrumentation
inputs only. Both slots verified all 13 protected raw resources in private
build snapshots alongside edited Edition, Reviews and Decks and added Kotlin.
Dispatch rejected drift in each resource, check.nix and the artwork manifest.
Replay exercised offline update, stop with invalid inputs and no display,
and attach-only recovery. Desktop peers, Nix dispatch, companion builds,
Gradle, APKs, installation, licenses and devices were simulated.


**Shared preparation and private recovery, December 22, 2026.** The previous
no-link builds left all three companion closures collectible. Each explicit
first-launch `--share` preparation now prints a fresh mode-0700 directory
under the account home (`.flux-preview-roots-*`). Keep its three Nix
`--out-link` entries in place alongside the separate preview result link.
Registered links protect runtime closures against ordinary GC. The receipt,
SSH wrapper and absolute paths alone do not. Earlier launches gain no roots.
Plans, standalone SSH preparation and private recovery create none.
Failed attempts may leave partial roots. Retire only the recorded directory
after its sessions and recovery needs end. See [launch instructions](prepare-preview.md).
Private recovery uses the saved pin and existing outputs, refuses missing
or changed prerequisites and never evaluates, rebuilds or re-shares.

Offline replay used the cached x86_64-linux shell derivation
`skxkkryxmdbj627lh2w9l5q5kv7f0z23-nix-shell.drv`, its stdenv and the
reviewed Git output. Run from FLUX with only these cached bins.

```sh
export PATH=/nix/store/svx59425zxp552p2b8gm11qj5r09b56i-bash-5.3p15/bin:/nix/store/mqvbf0flamqaq9c3ihb496aahag897n0-util-linux-2.42.3-bin/bin:/nix/store/xjl7p8dvyk2j53kqf7f43kdj4ypbxz7g-coreutils-9.11/bin:/nix/store/d64q19q1xjdwfhqx6czvrjgrhq0n3lcc-python3-3.14.7/bin:/nix/store/msr1v91ybfw6j12rs5mfl8ghb2rqsnsr-git-2.55.0/bin EVE_CHECKOUT=/home/bstar/projects/EVE/eve-convex GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_NO_LAZY_FETCH=1 GIT_ALLOW_PROTOCOL=""
python3 -IB scripts/prepare-preview.py --preflight --eve "$EVE_CHECKOUT"
python3 -IB scripts/test-prepare-preview.py -v
python3 -IB scripts/test-preview-workspace.py
```

All 39 preparation, 19 workspace, 7 remote preflight, 7 planner and 6 host tests passed without skips.
EVE base `f0d3112d181fe340fdabda8848aa35559def9522` validated 40 additions
and two workspace flake replacements. Both disposable worktrees use real
Git objects and reviewed overlays. The resume fixture saves its receipt
before forbidding publication. The Android transaction uses stand-ins
for device and build tools. All seven Preview source pins matched. The Rust
manifest binding matches `4d7d92b84dc190a0f09a42518083cb94c155ba982489f1f6e4f74140060190d6`
and passed `cargo test --frozen packaged_preview_sources_match_reviewed_manifest`
using cached `0bgmn87fz5j2nibc3bnpkw9vyvy6f708-nix-shell-env`.
No Nix package build, GC, network, real mapping,
SSH, display, SDK or device validation. Link checks cover build arguments
and fresh destinations with stand-ins only.

**Nested development.** Check `pwd` for flux-a → eve-a or flux-b → eve-b.
Run `nvim android/README.md` or use `"$EDITOR"` from that root. Run
`nix build --no-update-lock-file --no-link path:./workspace#android-model`
for the license-free model check. Use `codex login` privately in each
slot, or `/login` in optional Claude. Never share profiles or login codes.
The two homes share a Unix account. See [editor, authentication and isolation](prepare-preview.md#editing-inside-either-desktop).
The first-launch PNGs under `target/portfolio-proof` are fixture renders
at connection time, before a shell or editor appears.

**Named SSH desktop** now has an opt-in [host launcher](prepare-preview.md#prepare-the-named-ssh-desktop-launcher).
On godvii run `nix run --no-update-lock-file --impure .#preview -- --prepare-ssh`
from the trusted FLUX checkout only when preparing the host. Use its printed
absolute path on the client. Offline fixtures exercised relay argument
preservation, observer and controller reattach flags, stale paths and private
runtime checks. No launcher has been deployed or live SSH session verified.

**No live preview was opened.** Android Today, Forecast, Sky and You were reviewed at source level only, using native SwiftUI as the reference for the Kotlin/Compose work. No Android screen was opened on a device or emulator. The desktop preview and Android runtime checks are separate.

In the matching live graphical preview, request one action at a time with
personal SDK approval for that invocation only. `starflux-android unit`
runs only `:app:testDebugUnitTest` offline on a fresh snapshot of the
selected Kotlin edits without installing or launching. `starflux-android logs`
returns zero to 64 fixture W/E/F severity and approved tag pairs, with
unknown tags shown as `other`. No message bodies or streaming. Keep
`instrument` and `cold` on a separate manual emulator in its own prepared
slot with its own edits and cache. Never switch slots or retry automatically.
Keep both streams private. On failure inspect the stage, exit code,
`android/.local/<slot>/<action>.*/result`, reported Gradle log and available
test reports before deciding whether to retry. Stop old supervisors with
their matching controls and prepare fresh slots separately after upgrades.

**Launch preview opens or focuses the desktop viewer.** To build and open the fixture app on the separate manual emulator, explicitly invoke `starflux-android run` inside the selected desktop. Desktop placement alone says nothing about app readiness.

**One-action Android preview is opt-in.** On godvii, inside the matching
fresh flux-a or flux-b session, run `starflux-android preview` for the
provisioned stopped AVD. The graphical terminal tab menu offers **Preview
Android fixture** when the packaged app matches the named checkout.
Only an already approved caller can launch. The UI cannot inherit approval
from a child terminal. See [one-action preview](prepare-preview.md#one-action-android-preview)
for the offline command, prerequisites, foreground receipt and recovery.
The desktop button never starts Android. After editing Kotlin, explicitly
use `starflux-android update` with per-invocation approval to rebuild offline
on the same supervised emulator. Focus and reconnect never rebuild or install.

**Launcher and resume replay.** Both optional tests passed with the original
EVE checkout and the [reviewed 42-file overlay](prepare-preview.md). After
the first foreground result in either slot, edit or add regular single-link
Kotlin files under `android/app/src/{main,test,androidTest}/java/`. Keep
baseline paths present. Run the approved update above in that slot. Use
the approved `starflux-android stop` command to end the supervised emulator.
For a private launch, reconnect after closing the viewer by repeating Launch preview at the
same target with the receipt and named desktop intact. The replay verified
`starport desktop --session flux-a --attach-only` and preserved both slots’
edits. Desktop peers and Android tools were simulated. Current PORT debug
help matched the fixture through a temporary named wrapper. The older local
release binary lacks `--starflux` and `--remote-executable`. The packaged
named output and live reconnect remain unverified.

**Private Android artwork and spatial layouts.** The [combined review](android-decks-verification.md)
covers centered rows, 13 spread shapes, scrolling and enlarged cards. Both
fresh detached slots supplied 210 faces and five backs from the pinned Git
base. Only the private debug snapshots receive the verified WebPs. Without
art, snapshots retain the deck data for the paper and navy fallback. Keep
art out of source exports and releases. Visual checks still require a device.

**Earlier offline Decks & runes update.** The [verified input delta](android-decks-verification.md)
adds editable `Decks.kt` and the protected Swift resource `free_decks.json`.
Prepare a fresh pair and preserve older receipts, trees and edits. Both
slots package the same resource for offline preview, update and unit tests.
The guest can draw from five decks with 210 cards and runes across 49 spreads.
Device rendering, recreation and accessibility still need an approved host.

The earlier [diagnostics verification](android-diagnostics-verification.md) records the reviewed hashes and test boundaries. That update retained 33 of 36 overlay hashes in the same order. Only
`workspace/ANDROID.md`, `workspace/android-session.sh` and
`workspace/android-transaction.py` changed. Both disposable worktrees passed
preparation and replay. With simulated desktop peers and SDK tools, both
slots exercised provision, preview, unit, logs, update, stop and relaunch
through the dispatcher and session shell. Simulated Gradle failures returned
17 with a private log and Kotlin location. A subsequent explicit update
succeeded with the same supervisor. The log fixture dropped other PIDs,
removed messages and capped output at 64 events. Live stand-in children stayed supervised after return.
The tests cover early cleanup, post-start failure and stale stop refusal.
They do not exercise an SDK, device, desktop or real foreground app.

**Android guest specialty parity.** The EVE review reports 13/13 Android JVM tests passing, including the iOS Career & Work match for Rowan Feye via Shadow Work. The JVM test uses a synthetic advisor with Rowan’s specialties. The named Rowan assertion is in the unrun device test. At the eve-convex root, 442 tests passed and 130 failed. Typecheck failed with missing dependencies and the mobile guard was skipped. No Android build or live launch has been verified.

In the preceding review STAR/FLUX verified the [checker and both manifest hashes](prepare-preview.md) at the original checkout. Only `android/README.md`, `android/check.nix`, `GuestApp.kt`, `Model.kt`, `ModelTest.kt` and `GuestTest.kt` changed. The other 29 entries matched the previous manifest. All 50 preparation, workspace, remote preflight and host tests passed. Both disposable detached overlays passed all 35 checks and retry. Preparation rejected changes to the checker, source and an overlaid file. Companion builds and display checks were simulated.

The earlier `run` update changed only `workspace/android-session.sh` and `workspace/ANDROID.md` in the same 35-path manifest. Source preflight passed. Both temporary detached overlays matched all 35 files and passed retry using a temporary Git repository with read-only access to EVE objects. Companion builds and display checks were simulated.

During the earlier run review, all 49 preparation, remote preflight, workspace and host tests passed. The wrapper tests checked the Nix argv for both slots and failure propagation. Separately, the actual overlaid session script ran with inert Gradle, aapt2 and adb stand-ins for A (5041/5560) and B (5042/5562). Each verified the simulated install, launch, resumed activity and focus. All seven helper hashes and the Rust source binding matched. The Nix daemon was unavailable for a live Nix launch or rebuild. No real SDK, device or desktop was exercised.

The earlier Android v1 compatibility review covered partial advisor records, promotions and optional astrology fields. The review reported six changed digests across the same 35 paths. All 12 Kotlin model tests passed using cached Kotlin 2.2.21 and Nix JDK 17, and 24 fixtures were verified. These are Android review results. Device behavior, release builds, workspace 2 placement and live network behavior remain unverified.

The portfolio shelf and terminal UI now include **Preview** for local eve-convex on godvii. Open it directly or select a pending Preview row under Orchestrator. Review workspace 2 (allowed range 1–99) and enter the main display connector if more than one display is present. **Launch preview** or Enter explicitly requests launch or focus of a verified existing viewer. Esc or Cancel dismisses the prompt. A planner request expires after five minutes if unanswered. Acceptance records the decision, not proof of startup. Check the resulting status before retrying.

Portfolio and project rows show active worker counts, job state and elapsed time. Jobs move from submitted to running and finish as completed, failed, canceled or abandoned. Failed and abandoned jobs flag attention. The new planner uses newline-delimited JSON-RPC over MCP stdio, handles up to four concurrent delegations and processes cancellation and status calls while workers run. `get_status` reads jobs and requests. `request_preview` queues a request for a local member only. Neither delegation, polling, opening the portfolio nor receiving a request executes desktop commands automatically.

The last reported attached planner exposed only `list_projects` and `delegate`. Offline checks cannot establish which tools the current client has loaded. Use the following [rollout](../../CONTRIBUTING.md#local-portfolio-rollout) before relying on the new tools. Keep old windows and conversations open.

### Local portfolio rollout

From the trusted checkout at `/home/bstar/projects/star/starflux`, keep the
checkout unchanged between build and launch. Use a host with Nix daemon and
display access. The second command opens a graphical frontend.

```sh
nix build --no-update-lock-file --impure --no-link .#starflux .#preview
nix run --no-update-lock-file --impure .#starflux -- --graphical </dev/null
```

Git flakes omit untracked files. Here the impure evaluation reads only the
named missing planner, activity module and Preview inputs from the matching
checkout. A pure release needs these files in the Git source. Keep the
reviewed Preview manifest and its Rust digest in sync with the flake.

In the new window, open **Orchestrator** from the intended nonempty portfolio.
This refreshes its private planner.py. The same portfolio reuses its terminal
and saved command. An already running MCP server still has the old code.
Open **Planner tools** beside **Preview**. A server that predates the update
may still serve old tools. Unknown means the client’s loaded tools could not
be verified. Esc closes the panel without sending a message.

Wait for turns and jobs to finish, save drafts and record the conversation ID.
Stay in the same chat. Only use a client control that explicitly reconnects
`portfolio` alone. No nondisruptive refresh command is verified for these
launches. If that control is missing or uncertain, leave the session and
workers running. Do not reload all servers, reset the workspace, start a
second writer or change approvals.

If the original writer has exited, use a [tested resume path](../agent-lifecycle.md)
only when it preserves the same ID, portfolio directory, MCP configuration,
planning instructions and restricted launch options. The panel cannot relaunch
a client. See [upgrade checks](../project-management.md#checking-planner-tools-after-an-upgrade).
Check the client lists both `get_status` and `request_preview` and verify a
read-only `get_status` succeeds under existing permissions. Never submit a
Preview request as a probe.

Codex explicitly preapproves only `list_projects` and `delegate` with approval
prompts disabled. Check existing client tool filters and authorizations if
the new tools are hidden or denied. A preview request only queues the current
portfolio's local eve-convex project for user confirmation.

### Local fixture evidence

`target/portfolio-proof/planner-tools.html` shows stale and unknown terminal
panels at 32, 40 and 48 columns by 18 rows and at 112 × 30. The offline
harness used synthetic process records and clicked **Planner tools**. Down
and Enter left the panel open. Esc dismissed it. The harness did
not refresh a live client, grant authorization or resume a conversation.

The local activity capture is `target/portfolio-proof/activity.png`. The fixture portfolio and confirmation dialog are recorded in `target/preview-wV/portfolio.json` and `dialog.json` beside `preview.html`. The cell captures show the launch-or-focus action, workspace and display fields, Cancel and Launch preview. These are local UI fixtures only. They establish neither an attached planner upgrade nor a live desktop or Android launch.

## Resume on godvii

The user has authorized local launch on the **main monitor, workspace 2** once real prerequisites pass. No further launch approval is needed. The preview remains unlaunched.

Verified local input roots

- PORT `/home/bstar/projects/star/starport`
- SCREEN `/home/bstar/projects/star/starscreen`
- WM `/home/bstar/projects/star/starwm`
- FLUX `/home/bstar/projects/star/starflux`
- EVE `/home/bstar/projects/EVE/eve-convex`

In the previous review, two disposable detached worktrees matched all 39 reviewed inputs each. Retry succeeded. Editing a new file or either replacement in one tree blocked reuse and left the other tree, original inputs and temporary mapping intact. Companion builds were simulated.

### Manual workstation alternative to the integrated Preview button

From the trusted STAR/FLUX checkout root in bstar’s outer Hyprland terminal on godvii, run

```bash
nix run --no-update-lock-file --impure .#preview -- --launch
```

Omit `--launch` for read-only placement and source checks. Nix may still realize
the pinned tools. The flake uses `--impure` to include named pilot files from
the checkout when Git omits untracked helpers. It supplies Hyprland’s
`hyprctl` and the remote tools. A sole live output is automatic. With multiple
outputs, choose the main display by number in the terminal or press Enter to
cancel. For noninteractive use, append `--main CONNECTOR`. Focus never
identifies the main display.

Launch checks the chosen workspace (default 2) before preparation, builds the companions, prepares
private `~/.flux-preview-trees/eve-{a,b}` and `~/.flux-pair/sessions.json`,
then runs the placement dry run and launches flux-a only if it passes.
Existing session state, conflicting trees or an occupied target block first launch.
After a spawn attempt, `~/.flux-pair/.preview-started` blocks retries even on
timeout unless placement was verified. With a valid receipt, repeat
[Portfolio Preview](prepare-preview.md) at the same target to focus the
viewer or attach to the still-running named desktop after viewer closure.
This preserves local Kotlin edits in both slots. Inspect the viewer and
session before any manual recovery.
No SDK license is required for source review. Full Android tooling remains
separate. Wayland sockets were visible under /run/user/1000, but the worker had no XDG_RUNTIME_DIR, WAYLAND_DISPLAY or Hyprland session signature.
Live placement, companion builds and nested startup remain unverified.

### Source preflight

The read-only source preflight passed on `/home/bstar/projects/EVE/eve-convex` with locked Python 3.14.7 and Git 2.55.0. All 42 source hashes matched at the reviewed manifest, with 40 new paths and two replacements relative to `f0d3112d181fe340fdabda8848aa35559def9522` (`workspace/flake.lock` and `workspace/flake.nix`). Manifest SHA-256 was `60ca9fa7da421e2ba1e799ad2a8eccc63ef536dc9931b1b27093788beffa8ac5`. The synthetic CLI test rejected Python and Git alone for `--prepare` before preparation.

From a trusted source-only FLUX copy containing the current scripts, lock and agent skill, set `EVE_CHECKOUT` to the canonical absolute path of the trusted original eve-convex checkout. Git flakes omit untracked files and `path:.` copies the entire directory into the store. Exclude credentials, build outputs and private state.

```bash
/nix/store/d64q19q1xjdwfhqx6czvrjgrhq0n3lcc-python3-3.14.7/bin/python3 -IB scripts/prepare-preview.py --preflight --eve "${EVE_CHECKOUT:?set the original checkout path}"
```

Only the checkout path is needed for this first check. On x86_64-linux it uses the exact cached Python and Git outputs of the locked nixpkgs and local Git objects. Success returns `source_only_validated` without launch arguments. The default plan and `--prepare` still require the full remote shell. It needs no real monitor, host name, companion paths, SDK or session mapping. It executes the verified checker and reports the base, counts, replacement names and manifest digest without creating worktrees or running companion builds or launchers.

The [preparation guide](prepare-preview.md) records the approved checker SHA-256 and full base `f0d3112d181fe340fdabda8848aa35559def9522`. The original checker now supplies the validated flat JSON directly. FLUX cross-checks its ASCII list, verifies all digests and overlays 40 new files plus only the two clean tracked workspace flake files. The checker stays in the original.

The SDK-free model entry point is `workspace#android-model` in the overlaid eve tree. Full Android builds, licenses, KVM and device acceptance remain open, as do live placement, nested session startup, sharing, SSH reconnect and performance.

## Confirmed requirements

- Include the [pinned Nix requirement](../project-management.md) in every project assignment. Pin missing tools through the project's locked configuration when authorized or report the gap.
- The approved execution host is the current Omarchy workstation.
- Build eve-convex from scratch in native Kotlin with Jetpack Compose. The native SwiftUI iOS app is the sole product and behavioral oracle. Use native Android conventions for navigation, controls and system interactions.
- Make creation of a new named STAR/WM desktop session repeatable. “starvm” was a typo for STAR/WM. No separate STAR/VM provider, VM creation or nested virtualization is required. Verify Android emulator hardware acceleration on the target host.
- Provide the full STAR/FLUX development workspace through STAR/PORT over SSH, including projects, editors, terminals, agents, builds, logs, the Android emulator, test execution and device control. A test-only desktop is insufficient.
- Access a portable, shareable STAR/WM desktop through STAR/PORT over SSH. It should resize in real time with the client window, preserve live work between logins and deliver near-native performance. Verify performance against local use.

## Known context and safeguards

The Android project is greenfield. Discard all prior Android work because it targeted an obsolete site. All earlier Android recovery proposals across projects are superseded and must not be revived. Use the native SwiftUI app in `ios/` as the reference. Treat current Convex `mobile/v1` backend contracts solely as integration requirements.

STAR/FLUX can reconnect to live terminals and apps while their owners keep running across frontend disconnects. Host reboot ends the original processes. Saved layouts, screen previews and conversation references support [cold-start recovery](../cold-start.md). See also [app reconnection](../app-shelf.md).

## Named resize preview review

**Host integration remains unrun.** From the trusted FLUX root on godvii,
`nix run --no-update-lock-file --impure .#preview -- --launch` is the
[workstation launch](prepare-preview.md#workstation-launch) command.
It opens the desktop and is separate from the isolated test below.

FLUX builds the sibling checkouts at preparation time. PORT’s
`nix-build default.nix -A named --no-out-link` checks named-session options
and links the release binary built from `src`. WM’s
`nix-build default.nix --no-out-link` includes `src/wl/outputs.rs`.
It sets the preferred mode before publishing the current state so bound
clients receive both flags. The package disables checks, so building it
does not prove the wire test passed.

SCREEN declares `src/compositor/nested.rs` in `package-files.txt`. FLUX stages
the listed files in order and adds the manifest and both flake files separately.
The staged Linux compositor and handlers track initial configure and hold
stale frames and new clicks until the matching root commit and presentation. A staging
check with build calls intercepted verified that FLUX staged each of the 41
listed files, the manifest and both flake files once. All 44 matched SCREEN
byte for byte, including every Rust file under `src`.
This verifies source selection only. No companion rebuild or live run was
verified. The reviewed FLUX manifest binds the launcher, not sibling revisions.

### Live named resize across PORT, CORE, SCREEN and WM

Run as a non-root x86_64 Linux user with Nix, writable private storage in
`/tmp`, Unix sockets, PTYs and readable procfs for your own children. Use
sibling checkouts of current STAR/SCREEN and STAR/WM with named resize
support. From STAR/PORT, build the opt-in host runner with Bash and GNU
coreutils, then run it outside the Nix builder.

The helper snapshots SCREEN's flake, lock, `package-files.txt` and only the
files listed there. Keep that list current. PORT and WM use local Nix imports
with their own filtered source sets. All three include untracked inputs
without staging. Pass `--offline` to the helper for a cached build.

```sh
runner=$(./tests/build-named-resize) || exit 1
"$runner/bin/test-named-resize" --preflight &&
  "$runner/bin/test-named-resize"
```

Only the final live command prints `PASS named resize`. Preflight checks
the packaged tools, graphics files and CLI help. Missing dependencies or a
failed check exit nonzero. To exercise just the offline geometry, PTY paint,
mouse reporting and detached-child cleanup checks, run
`nix-shell default.nix -A shell --pure --run 'python3 -B tests/test_named_resize.py -v'`.

The runner uses the release PORT Rust build with a test wrapper that leaves
PATH and SHELL to the clean runner environment. It uses the projects' locked
CORE dependencies, production SCREEN and WM, pinned software graphics, a
private headless Sway and temporary HOME and runtime directories. It runs
`starport desktop --session proof --starflux` locally. Only at the final
`STARFLUX_DESKTOP_START_BIN` hook does a test helper launch a mouse-reporting
foot client. This does not exercise the FLUX app suite, SDK or SSH.

Each checkpoint prints viewer dimensions, client PID and PTY geometry,
click coordinates, WM PID and socket inodes. The test checks a fresh colored
target in the outer screenshot, clicks it through Sway and waits for both
the reported cell and a background repaint. It checks 1280×800, a rapid
burst ending at 1120×700, Ctrl+Shift+D followed by `--attach-only`, and a
second burst ending at 1360×820. Intermediate sizes may coalesce. The CORE
session, WM control and nested display sockets, broker and probe must persist
with one helper invocation. The runner limits the live run to 180 seconds
and reaps its own descendants, including detached servers, on failure.

## Reported results and remaining verification

STAR/SCREEN reports successful isolated output resizing and H.264 resize
tests. The named PORT → SCREEN → WM → FLUX chain remains unverified.
eve-convex reports a native greenfield Android guest slice written against
iOS `f0d3112d`, with static checks only. Android license approval, KVM
access and acceleration, compilation, device tests, concurrent sharing
and remote performance remain outstanding. FLUX fake-target tests cover
dispatch and isolation only. The workflow and acceptance checks below
are proposals wherever runtime evidence is absent.

Earlier companion reports (cached toolchains) record 45 passing STAR/PORT
tests and 70 passing STAR/SCREEN tests. In the PORT checkout the pinned
command is `nix-build default.nix -A named --no-out-link`. Use
`bin/starport` under the returned output. The local release is stale.
Source-built `starport desktop --help` confirmed `--ssh`, `--session`,
`--starflux` and `--attach-only`. Those builds also verified
`starscreen --help` and `starwm wayland --help`. No live SSH proof exists.

Sharing is for trusted users of the same account only. Enable `--share`
explicitly at creation. Each independent trusted connection uses
`--view-only`, with a maximum of four viewers. PORT requires `--ssh godvii`
and FLUX uses the prepared host wrapper for both sharing modes. Only the
controller sees **Sharing · N viewers** and **Stop sharing**. Stopping or
detaching the controller permanently revokes viewing for that desktop.
After controller detach, use [explicit private reattach](prepare-preview.md#trusted-viewing-on-first-creation-only)
with the saved immutable preview executable and `--reattach-private --local-pin "$pin"`. The GUI cannot reuse a shared reservation.

## Preview placement on godvii

The approved target is the main monitor on godvii, workspace 2. Sandbox
EPERM left it unlaunched. Only synthetic compositor responses were tested.
Desktop review requires no SDK installation, license acceptance or KVM.

The launcher `scripts/preview-workspace.py` checks the exact connector and
description from the outer Hyprland session. It refuses an occupied or
misplaced 2, a pinned window on the main output, an open special workspace
there or a possible existing viewer. Only `--launch` or `--reattach-private` may focus the main
monitor and select or create 2. It checks again after each dispatch and
never moves or closes existing windows. Success requires a single new
mapped, visible PORT window matching the live child PID, output and workspace.
The private creation argv is `starport desktop --session NAME --starflux`.
Private local launch and reattach omit `--ssh HOST`. Local help checks omit
that requirement. PORT’s `Usage: starport desktop [OPTIONS]` allows local
launch when the option declarations include `--session <NAME>` and
`--starflux`. Reconnect additionally requires `--attach-only`. The stale
release advertises attach-only but lacks both `--starflux` and
`--remote-executable`.

The local launcher sets `STARPORT_BIN`, `STARSCREEN_BIN`, `STARWM_BIN`,
`STARFLUX_BIN` and `STARFLUX_DESKTOP_START_BIN` from the validated outputs.
PORT uses SCREEN and the separate desktop-start helper. SCREEN starts WM,
which uses the same PORT for the creation hook. Both `PATH` and
`STARSCREEN_PORT_PATH` contain the three companion bin directories followed
by the locked remote tool directories, including the helper. No ambient
search path, credentials or user configuration directories are copied.
The helper reads the account mapping and starts FLUX with private session
directories. Reattachment never invokes the creation hook.

SSH deployment is separate. Install and validate the execution host's own
pins and mapping there. Never forward local executable paths, PATH, launcher
overrides or configuration through SSH. Only the mapped name selects a session.

### Local preview command

Run from the same source root used to enter the locked FLUX remote shell.
If any launcher is untracked, use a clean source-only copy containing the
current project sources, lock, agent skill, preparation and launcher scripts.
Exclude credentials, state and build outputs. From that copy run
`nix develop --no-update-lock-file path:.#remote` and stay in that directory
for both validation and launch. A Git flake can omit the script embedded
in the helper even when the working-tree Python command succeeds.
For fully tracked sources use `nix develop --no-update-lock-file .#remote`.

Set the Bash array
`pair` from the independently approved ordered plan matching the existing
private mapping. Use the actual account state directory, two real writable
disjoint trees and fresh lowercase slugs of at most 32 characters.
Set SESSION to one mapped slug. Supply PORT_BIN, SCREEN_BIN and WM_BIN
as described below and HYPRCTL_BIN from the workstation's trusted locked
Hyprland build. Verify all four output paths and their revisions first.
Confirm PORT supports local desktop creation without SSH and starts the
viewer in the same process. Unsupported or ambiguous help blocks dispatch.
Set MAIN and DESCRIPTION to the exact connector and description confirmed
by the operator. Run from any ordinary workspace. For example, replace
the sample mapping below with the approved values before running.

```bash
pair=(--host godvii --state "$HOME/.flux-pair" flux-a eve /work/eve-a flux-b eve /work/eve-b)
SESSION=flux-a
preview=(python3 -IB scripts/preview-workspace.py "${pair[@]}" --session "${SESSION:?}" --main "${MAIN:?}" --description "${DESCRIPTION:?}" --hyprctl "${HYPRCTL_BIN:?}" --starport "${PORT_BIN:?}" --starscreen "${SCREEN_BIN:?}" --starwm "${WM_BIN:?}")
"${preview[@]}"
```

Only for explicit creation after a successful dry run, use

```bash
"${preview[@]}" --launch
```

The dry run leaves focus unchanged. Allow selection to finish without
switching workspaces. There are no automatic retries. Exit 0 means dry-run checks passed or the
new viewer was observed on 2. A started-unverified result can leave a
running process. Inspect it before retrying. Placement alone proves
neither nested FLUX startup nor Android or full app readiness. No live
local contract or placement has been verified in this sandbox.

## Read-only Omarchy evidence before creation

Run on the approved workstation in a graphical terminal. Use the intended
pair from the saved plan independently of the private mapping. Replace
the examples with real values. Order selects Android A then B. This is
a fresh-pair check, so reserved state fails even for a healthy live pair.
Never delete existing state to make this pass.

Enter the locked shell first. Nix may need to realize the shell separately.
Use the source-only alternative below if launcher files are untracked.
The validator compares all three checkout scripts with the immutable hook source.

```bash
nix develop --no-update-lock-file .#remote
pair=(--host godvii --state "$HOME/.flux-pair" flux-a eve /work/eve-a flux-b eve /work/eve-b)
python3 -IB scripts/validate-host.py "${pair[@]}"
```

This first inventory deliberately reports missing companion evidence.
For the complete check, supply absolute store executables verified against
each companion project's own locked output. Record each revision, lock
and entry point alongside the report. A store pathname cannot prove the
companion revision. Never use ambient PATH discovery. Only supply trusted
binaries whose help is side-effect free. With PORT_BIN, SCREEN_BIN and
WM_BIN set to those paths, optionally capture stdout in a new private file
outside the source and pair trees.

```bash
(
  umask 077
  set -C
  python3 -IB scripts/validate-host.py "${pair[@]}" \
    --starport "${PORT_BIN:?}" --starscreen "${SCREEN_BIN:?}" --starwm "${WM_BIN:?}" \
    > "$HOME/flux-host-evidence.json"
)
```

By default exit 0 requires all listed checks. Add `--desktop-only` for a
preview to use only `desktop_preflight_passed` for exit status. The report
still includes `android_prerequisites_passed` (wrapper, workspace locks
and KVM), and `preflight_passed` covers both groups. SDK availability and
acceleration remain untested. A missing SDK does not block desktop review.
Exit 1 indicates gaps in the selected checks and 2
indicates invalid arguments. Use a fresh evidence filename each time.
The report includes store paths and fixed check names. It excludes the
mapping, environment, tool output and raw errors. The validator checks
the remote shell's declared paths, launcher source and embedded skill,
private mapping and planned state separation, workspace lock structure,
owned Wayland socket, render node access and KVM API 12. It opens KVM
read/write for a version query only. It never evaluates target flakes,
connects to a display or SSH, creates session state, invokes Android,
accepts licenses or starts desktops. Socket and device checks cannot
prove rendering, nested identity or accelerated execution.

Only probe `starport desktop --help` for `--ssh --remote-executable --session --starflux`,
`starscreen --help` for `--port --ssh --remote-executable --starflux`, and
`starwm wayland --help` for `--port`. Missing or failed help leaves that
contract unverified. Never fall back to a launch. The command after WM’s
`--` belongs to PORT and is outside the scope of WM help. FLUX’s
`agent skill` prints the embedded document. Its graphical arguments below
are checked against the CLI source and launcher plan only.

Offline regression checks use
`nix develop --no-update-lock-file -c python3 -IB scripts/test-validate-host.py`.
Fixture success supplies no workstation evidence. For the approved local pilot,
follow the creation and attach commands below for each name, verify the
actual distinct desktop bindings, then use `starflux-android accel` in
each private terminal after operator license review. Record actual emulator
acceleration, full workspace behavior, sharing, resize, reconnect and
local performance comparisons under Proposed checks. None are inferred
from preflight.

## Launch chain and prerequisites

Use each project's locked tools. Confirm the client has pinned STAR/PORT,
SSH credentials and the host alias. The execution host needs pinned
SCREEN and nested WM with the named startup hook, a working Wayland
graphics runtime, Nix flakes and daemon access, and the FLUX remote
shell launcher on the hook's PATH. Prepare the private mapping below
and two trusted, disjoint writable trees. Locked eve-convex workspace
flakes are needed for Android checks.
Verify Android licenses manually with the operator and check host KVM
permissions before emulator use. Never accept licenses automatically.

From the pinned PORT environment, request creation once per fresh name.
Replace HOST and NAME with the mapped alias and session.

```bash
starport desktop --ssh HOST --session NAME --remote-executable /home/bstar/.flux-ssh/starscreen --starflux
```

The downstream argv are shown for review only. PORT requests SCREEN,
then WM runs PORT inside the new desktop.

```text
starscreen --port NAME --ssh HOST --remote-executable /home/bstar/.flux-ssh/starscreen --starflux
starwm wayland --port -- starport --start-starflux-session NAME
```

The inner PORT hook invokes `starflux-desktop-start --session NAME` once.
Disconnect only the viewer. Reconnect with
`starport desktop --ssh HOST --session NAME --remote-executable /home/bstar/.flux-ssh/starscreen --attach-only`.

Do not repeat the creation hook on reconnect. If startup failed, inspect
the host logs and reserved state before using the manual procedure below.

## Proposed workflow

Provision each named STAR/WM session from the same recorded project revisions and Nix locks. Launch the full STAR/FLUX workspace and STAR/PORT over SSH with pinned tools. Have each project and agent enter its own locked environment on the execution host. Record the Nix entry points and versions for replay.

STAR/FLUX now has a locked remote shell and a paired preflight and opt-in in-desktop launcher. Android tooling remains with eve-convex. Check host graphics, SSH credentials, virtualization support and access to `/dev/kvm` separately. Keep writable AVDs, build caches, ADB keys and test artifacts outside the Nix store.

Open the full STAR/FLUX workspace in the named STAR/WM session. The optional **Test Desktop** controls proposed in STAR/WM’s `docs/fleet-native/test-desktops.md` and `docs/fleet-native/starflux.md` may complement that workspace with per-project and per-worktree actions. Full workspace access must work without them.

1. Pin the selected iOS commit and build. Document observed behavior and write acceptance scenarios with steps and expected results. Start a fresh Android project and prove the first guest journey against that iOS baseline.
2. Identify each desktop by host and session name. Track emulator runs by project, checkout, worktree and target within the session. Keep a warm emulator with private writable AVD data, ports and ADB server. Verify the serial and package before device actions. Expose logs, screenshots, rebuild with retained data and a separate clean fixture run. Keep the last working app visible after build failure. Separate viewer disconnect, stop run and end desktop so teardown affects only owned resources.
3. Let one controller request real output dimensions and scale through STAR/PORT and STAR/SCREEN to nested STAR/WM. Acknowledge the applied dimensions and scale with the corresponding frame. Map clicks using that frame’s geometry and fitted bounds. Keep peers view-only until an explicit control handoff.

## Optional Android controls inside FLUX

Use a development terminal with the launcher's original private HOME,
Wayland display and pinned PATH. Run only the desired line. These are
independent manual actions. Launch, reconnect and recovery issue none.

```bash
starflux-android state
```

Right-click the local terminal tab and choose **Preview Android fixture…**
to review the guide and pinned terms in a separate read-only window.
Enter closes it. Approval is available only through a trusted operator’s
manual command in a private session shell with interactive viewers disconnected.
Follow the [first-use sequence](prepare-preview.md#one-action-android-preview)
for personal approval, versions, provision, preview, stop and relaunch.
Use a separate invocation for each approved action. Other manual actions
include `accel`, `emulator`, `run`, `instrument` and `cold`. Use `unit` in the matching live preview. Warming A does
not warm B. The Nix lock pins the toolchain but does not lock Maven artifacts.

Check state and ownership before operating on a device. Start the emulator
only on explicit request, instrument a ready target and stop only the owned
run. The wrapper accepts one literal action and returns the target status.
It checks the private mapping and recorded desktop binding, resets the
working directory and private cache paths, and drops inherited Android
overrides. Ordered row one selects A and row two selects B regardless of
the session spelling. The target project owns device and port isolation.
For manual actions other than preview, the underlying commands are

```bash
nix run --impure --no-update-lock-file path:./workspace#android-a -- ACTION
nix run --impure --no-update-lock-file path:./workspace#android-b -- ACTION
```

For untracked FLUX launchers use `nix develop --no-update-lock-file path:.#remote`
from a source-only FLUX tree including the local scripts and lock, without
staging. Exclude secrets, build outputs and state from that tree and from
the Android workspace source copied to the store. The same path reference
replaces `.#remote` in the manual commands below.

## Paired launch on the execution host

This is the manual alternative when the creation hook is disabled.
Never combine both launch paths. The helper never connects over SSH.
Run it inside the selected nested STAR/WM desktop. The host alias and session are operator assertions. The helper checks the
owned Wayland socket and records its path and inode for later comparison.
Do not run it from the outer compositor or a bare SSH shell.

From this FLUX checkout on the host, use Bash and substitute two existing,
disjoint writable checkouts and a short, existing private state parent
(owned by you, mode 0700, outside both trees and the store). Keep the same
ordered pair in each terminal. Use fresh names and a dedicated parent per
pair. Short paths leave room for Unix socket names.

```bash
pair=(--host godvii --state "$HOME/.flux-pair" flux-a eve /work/eve-a flux-b eve /work/eve-b)
nix develop --no-update-lock-file -c python3 scripts/remote-preflight.py --plan-only "${pair[@]}"
flux_desktop() {
  nix develop --no-update-lock-file .#remote -c python3 scripts/remote-preflight.py "$@" "${pair[@]}"
}
flux_desktop
```

Both checks print JSON without creating session state. The second checks
the packaged FLUX agent skill against the checkout and requires Codex, Git,
Bash, Nix, Python and Kitty. For independently authorized Claude Code use
`STARFLUX_ALLOW_CLAUDE=1 nix develop --impure --no-update-lock-file .#remote`
in place of the function's Nix prefix and pass `--require-claude` on checks
and launches. No login credentials are copied.

1. In STAR/PORT select the SSH host `godvii`, confirm both names are unused
   and create/open the named desktop `flux-a`. In its terminal, from this
   checkout, define the array and function above and run
   `flux_desktop --launch flux-a`. Leave the foreground launcher running.
2. Open a separate named desktop `flux-b` on the same host. Repeat the
   definitions there and run `flux_desktop --launch flux-b`. Each launch
   reserves only its own state and starts pinned Kitty on Wayland with
   `starflux --graphical --workspace NAME --directory WORKTREE` as argv.
   The session slug names the FLUX workspace. Project is a recorded label.
   Check the initial terminal directory, open a development terminal, enter
   the target project's own locked environment and run its checks. Use
   FLUX's agent workflow with the packaged Codex and authenticate separately
   in each private home. See [agent instructions](../agent-skill.md).
   Android tools and device access still belong to the target project.
3. To detach, disconnect only the PORT viewer. Leave the desktop, launcher,
   Kitty and FLUX running. To reconnect, open the same host and existing
   name in PORT. In another terminal there repeat the definitions and run
   `flux_desktop --reattach flux-a` (or `flux-b`). This verifies the mapping
   without opening another window or testing process health. PORT performs
   the actual reattachment.
4. If the window exited, inspect the launcher's error, fix the cause and run
   `flux_desktop --recover flux-a` inside the same desktop. Recovery reuses
   the saved state and rejects changed bindings or a busy launcher. If the
   socket changed, state creation was interrupted or the desktop disappeared,
   preserve the old state for inspection and start a fresh pair with new
   names and parent. Never evaluate JSON as shell text.
5. To terminate intentionally, save work, finish agents and terminal jobs,
   close FLUX and explicitly end the selected desktop through its session
   manager. The helper never stops desktops or removes data.

Each session gets private home, XDG runtime/data/config/cache/state, agent
and build directories. The absolute Wayland socket and host audio runtime
remain accessible. This separates application state within one account,
without providing a security boundary. For unattended launch, PORT/SCREEN
must expose an authenticated create-only or attach-existing operation keyed
by host and name, with a STAR/WM post-ready hook that runs an argv vector
in the selected desktop's terminal with its Wayland and runtime environment.
It must report identity and startup errors and keep the process alive on
viewer disconnect. Verify this behavior before relying on unattended launch.

Run `nix develop --no-update-lock-file -c python3 scripts/test-remote-preflight.py`
for offline checks using fake Kitty, FLUX and Nix. Append `AndroidTest`
to run only the fake-display Android checks without Unix socket access. Live
graphics, persistence, agent login and device access require host acceptance.

## Proposed checks

1. On the target host, check emulator hardware acceleration support and confirm that the running emulator uses it. Create a fresh named STAR/WM session and connect through STAR/PORT over SSH. In STAR/FLUX, open a project, edit a file, run a terminal command and an agent task, build, inspect logs, control the emulator and run tests. Repeat in a second fresh session with the same Nix locks and independent writable state. Compare resolved tool paths and versions and verify neither session requires a host SDK or manual tool installation.
2. Run the guest scenario on the pinned iOS build first. Record each screen, navigation result and persisted state, then compare Android under matching data, locale, time zone, date and text scale. From clean data, accept the age agreement, search for an advisor, open their profile, go back and relaunch. Verify that Android matches iOS at each step, including whether acceptance persists.
3. Run two worktrees simultaneously in separate named sessions with separate devices. Fail one build, verify the previous app remains usable and rebuild successfully. End one desktop and confirm the other emulator and FLUX terminal continue. Check for leaked processes after repeated teardown.
4. With the accelerated emulator open, drag continuously from 1920×1080 to 1280×720 and back. Verify actual output sizes, scale, unchanged process IDs and accurate clicks during and after resizing. Drop SSH and reconnect from another client to the same named session. Verify that editor buffers, terminals, agent tasks and emulator state survive. With two clients, verify only the controller can resize or send input before and after handoff.
5. Follow the [matched workload and STAR/PORT measurement guide](workspace-performance.md) for paired runs and limits. Compare host build and emulator timings, CPU, GPU and memory with the same workload run locally. Separately compare remote input latency, delivered fps and frame timing with local interaction. Profile CPU readback and software x264 encoding as possible bottlenecks.

## Open decisions

- Agree on measurable performance thresholds.
- Confirm release acceptance against the guest slice baseline `f0d3112d`. Android API levels and test platforms remain open.
- Confirm the client platform and sharing model, including who may grant control and what happens when the controller disconnects.
- Choose how to preserve real-time resizing during recording, for example by starting a new recording segment at each accepted size change.

## Opt in to automatic desktop startup

On the host, use the account's actual home from the password database.
It must be owned by that account, free of symlinks and not writable by
group or others. For a **fresh pair**, replace the host alias, labels and
absolute paths below with your own. Use two writable, disjoint worktrees
outside the state directory. Run in the pinned remote shell. Stop if the
directory exists and inspect the existing pair before making any changes.

```bash
(
  set -eu
  umask 077
  mkdir -m 700 "$HOME/.flux-pair"
  cat > "$HOME/.flux-pair/sessions.json" <<'JSON'
{
  "host": "godvii",
  "pair": [
    ["flux-a", "eve", "/work/eve-a"],
    ["flux-b", "eve", "/work/eve-b"]
  ]
}
JSON
  chmod 600 "$HOME/.flux-pair/sessions.json"
)
```

This single private file holds two ordered triples of session, project
label and worktree. Keep the order and paths stable. The launcher rejects
symlinks, shared files and other owners. Remove the mapping to opt out
without deleting either workspace. No client can choose a mapping path.

Use a checkout that includes `scripts/remote-preflight.py` and
`docs/agent-skill.md` in the flake source. Git flakes omit untracked files.
For an unindexed source distribution use `nix develop --no-update-lock-file path:.#remote`
only from a clean source-only directory, since Nix copies the entire
path to the store. For a Git checkout with both files tracked, enter
`nix develop --no-update-lock-file .#remote` on the host. The inner STAR/PORT
startup hook should spawn the following argv **once**, only on explicit
creation of the mapped named workspace, after the nested Wayland socket
is ready. Never run on attach, focus, restart or retry.

```bash
starflux-desktop-start --session flux-a
```

Use the same command manually inside that desktop if creation skipped
the hook. Replace flux-a with flux-b in its own desktop. Pass the name
as one literal argument matching `[a-z][a-z0-9-]{0,34}`. Use the host
remote shell PATH or STARFLUX_REMOTE_PATH, absolute XDG_RUNTIME_DIR,
WAYLAND_DISPLAY pointing to the owned socket and the shell's graphics
environment. Keep the foreground child supervised asynchronously and
capture stderr. It waits for Kitty and returns its exit status. Invalid
configuration, an unknown name or existing state fails with status 2.
Do not automatically retry a failed launch.

For manual recovery after state was reserved, first confirm the old
launcher has exited. Inside the same still-running desktop, from the
checkout in the remote shell, verify the binding and then recover using
the exact values from the mapping.

```bash
pair=(--host godvii --state "$HOME/.flux-pair" flux-a eve /work/eve-a flux-b eve /work/eve-b)
python3 -I scripts/remote-preflight.py --reattach flux-a "${pair[@]}" &&
  python3 -I scripts/remote-preflight.py --recover flux-a "${pair[@]}"
```

Recovery takes a nonblocking lock and requires the original socket path
and inode. If verification fails, preserve the state and investigate the
binding. A recreated desktop needs a fresh session arrangement.
