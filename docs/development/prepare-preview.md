# Prepare the godvii workstation preview

## Editing inside either desktop

In a fresh FLUX terminal, run `pwd`. **flux-a** starts at
`~bstar/.flux-preview-trees/eve-a` and **flux-b** at
`~bstar/.flux-preview-trees/eve-b` on the host. The terminal’s own
`$HOME` is private to that slot. Stay at the project root and run

```sh
command -v nvim
"$EDITOR" android/README.md
```

Press `i` to edit, Esc then `:wq` and Enter to save, or `:q!` to discard.
The remote package supplies Neovim with `--clean -i NONE`. Both `EDITOR`
and `VISUAL` default to its absolute wrapper path. The desktop launcher
accepts an explicit executable path only when it resolves by name on the
locked search path. Set overrides inside the slot for individual commands.
No host installation, personal plugins or dotfiles are needed.

For the license-free Android model check, run from that same root

```sh
nix build --no-update-lock-file --no-link path:./workspace#android-model
```

This uses the prepared workspace lock. It requires Nix access and available
inputs. It does not approve SDK terms or exercise an emulator.

For optional agent access, first check that `$CODEX_HOME` and
`$CLAUDE_CONFIG_DIR` point into the intended private slot under
`.flux-pair`. In an unshared terminal run `codex login` and follow its
interactive prompts, then `codex login status`. If enabled, start `claude`
and use `/login` there. Authenticate separately in each slot. Keep tokens,
login codes and auth files out of commands, screenshots, project trees and
handoffs. Never link or copy a host profile. Separate homes, caches and
worktrees prevent accidental mixing. Both desktops run under one Unix
account and share host services and the Nix store. Treat both as trusted.

## Portfolio Preview

From a terminal on the outer godvii desktop, open a new graphical window
from the trusted checkout. This leaves installed copies and other sessions alone.

```sh
cd /home/bstar/projects/star/starflux &&
  nix run --no-update-lock-file --impure .#starflux -- --graphical </dev/null
```

The flake uses the checkout to include unindexed pilot helpers. Existing
windows keep their running UI. Open a portfolio heading in the new window
and click **Preview**. Choose workspace 1–99 (default 2) and enter
the main monitor connector. A single display is automatic. With several
displays, the host app can prefill the connector from
`STARFLUX_PREVIEW_MAIN`. Focus alone never selects the main display.
Use Tab to edit the target. Choose **Launch preview** or press Enter once
to open, focus or reconnect to the eve-convex desktop at the same target.
Cancel or press Esc to dismiss. Worker submission does not confirm placement
or Android readiness.
Opening the portfolio or canceling the form launches nothing.

The app invokes its pinned Nix executable from the trusted
`/home/bstar/projects/star/starflux` checkout. Keep the reviewed host
checkout and the package in sync. The header shows pending, the last
verified placement or the failure cause. For private launches, repeat Preview with the same
target to check and focus a running viewer. A private receipt binds the
verified window address, placement, PID, executable, boot and process start
time to the original launch. If that viewer has exited, repeat **Launch
preview** or the same workstation `--launch` command. Keep the original
monitor and workspace free. FLUX verifies both registered trees, mapping,
preparation receipt and reviewed workspace controls. It leaves changed and
added Kotlin files in either slot untouched. First preparation and retries
without a verified launch still require the exact reviewed overlay.

The named PORT output links to the package launcher. FLUX checks the
viewer executable against the resolved launcher or its executable sibling
`.starport-wrapped` before recording placement and before reattaching.

Reconnect requires the same boot, pinned viewer executable, a held
`flux-a/desktop.json` lock and the original owned Wayland socket served by
the named STAR/WM process. FLUX runs only `starport desktop --session flux-a
--attach-only` and verifies the replacement window. It never repeats the
startup hook, builds edited Kotlin or starts Android during reconnect.

If proof is missing, inspect the existing named desktop and viewer before
retrying. If only Kitty exited, use the [desktop recovery procedure](portfolio-brief.md)
inside the original verified desktop. A missing desktop, stale binding or
unverified spawn requires operator inspection. Preserve both trees and
the mapping. Never clear a reservation to force another launch.

A running viewer confirms desktop placement only. Use `starflux-android state`
inside the selected session to check Android. With the separate manual emulator ready, run
`starflux-android run` in that session’s development terminal to ask the
matching eve-convex workspace to build and open the app for inspection.
For a supervised graphical preview, use `starflux-android update` instead.
For a stopped, already provisioned AVD, use the one-action preview below.

## Guided Android setup

Disconnect interactive viewers. In a private local development terminal
inside the selected prepared **flux-a** or **flux-b** desktop, run
`starflux-android setup`. Keep another private terminal in that same slot
with shell history disabled. Confirm exclusive input by typing the requested
session name with the word `private`. Read the prepared guide and pinned
license text in the first terminal. Stop if any part is missing or unacceptable.

Choose `fresh` only for a new stopped slot. The checklist shows one command
at a time for versions, provision and offline state. Personally decide on
each invocation and type it yourself in the second terminal. Never export or
store approval. Versions and provision may download dependencies. Wait for
exit zero before typing the requested completion phrase in the guide.
After a failure inspect the logs before requesting the same line again.
Provision requires a fresh confirmation that the slot is still unprovisioned.
Press Enter at any prompt to cancel. This cannot cancel a separate command.

For a known provisioned, stopped slot choose `ready` to see only offline state.
Existing data blocks fresh setup. Inspect partial or uncertain state manually.
The guide refuses inherited approval, redirected streams, shared reservations
and manual or graphical emulator reservations. It cannot detect every viewer,
verify another shell’s exit code or establish readiness from files alone.
It never sends input, starts an SDK action or launches a preview.

## One-action Android preview

In the packaged graphical desktop, right-click a local terminal tab in
**flux-a** or **flux-b** and choose **Preview Android fixture…** (Review).
A separate read-only Kitty window checks the session binding and shows
the prepared guide and pinned terms offline. Scroll back to read them.
Press Enter or close the window to dismiss. This never accepts terms,
sends input to a pane, provisions an SDK or starts a preview. If review
fails or output is incomplete, stop and check the prepared session.

The UI can receive remote input, so it has no approval control. Only a
trusted operator with exclusive input in a private session shell should
perform the manual steps below. Disconnect interactive viewers first.
Desktop startup strips approval. Portfolio **Launch preview**, focus,
reattach and recovery remain desktop-only.

Use the development terminal in the freshly prepared **flux-a** or
**flux-b** desktop on godvii. Keep the original private HOME, nested Wayland
socket and locked PATH. From that slot’s prepared EVE root, you can also read
`workspace/ANDROID.md` and display the pinned terms with

```sh
nix --extra-experimental-features 'nix-command flakes' eval --no-update-lock-file --raw path:./workspace#androidLicense.x86_64-linux
```

Stop if any terms are missing or unacceptable. Only after personally
accepting all applicable terms, including the Google APIs image terms,
supply the approval prefix yourself on each line. Never export it, save it
or automate acceptance. Run one line at a time and wait for success.
The first two actions may download dependencies. Repeat them separately
for each fresh slot. Provision prepares the AVD and verifies an offline build.

```sh
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android versions
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android provision
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android state
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android preview
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android stop
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android preview
```

After the first foreground result, edit or add single-link regular Kotlin
files below `android/app/src/{main,test,androidTest}/java/`. Keep baseline
paths present and leave other inputs unchanged. After personal approval,
use `EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android update` in that slot
to rebuild offline and foreground the existing supervised emulator. Wait
up to 600 seconds. Inspect private preview logs and `update.*/result`
before retrying. Failure never requests a fresh launch or promises rollback.
Use `run` only for the separate manual emulator.
Wait for stop to exit zero before the next preview. The last preview stays
running until closed or explicitly stopped with the same approved stop line.
Approved state checks the same cached app offline with builders disabled,
as do preview, update, unit, logs and stop. Plain state omits the SDK and cannot verify that cache.

In the matching live graphical preview, request one action at a time with
personal SDK approval for that invocation only. `starflux-android unit`
runs only `:app:testDebugUnitTest` offline on a fresh snapshot of the
selected Kotlin edits without installing or launching. `starflux-android logs`
returns zero to 64 fixture W/E/F severity and approved tag pairs, with
unknown tags shown as `other`. No message bodies or streaming. Keep
`instrument` and `cold` on a separate manual emulator in its own prepared
slot with its own edits and cache. Never switch slots or retry automatically.
For each separately approved manual invocation, STAR/FLUX passes one literal
action through the selected slot’s Nix app and returns its exit status.
`starflux-android instrument` selects six WireTest decoder checks and thirteen
GuestTest checks. `starflux-android cold` repeats GuestTest’s
`freshGateAndRelaunch`, force-stops the fixture, then runs ColdStartTest’s
`acceptedAfterProcessExit` with `coldStart=true`. The repeated setup adds
no new test. Both actions assemble offline and install on the slot’s serial.
Each selector requires adb exit zero, one exact JUnit count, terminal code
`-1` and distinct successful statuses for every expected class and test.
Skipped, incomplete and failed-assumption runs fail even with a matching count.
Inspect the private build’s `instrumentation.log` and selector logs on failure.

Keep both streams private. On failure inspect the stage, exit code,
`android/.local/<slot>/<action>.*/result`, reported Gradle log and available
test reports before deciding whether to retry. Stop old supervisors with
their matching controls and prepare fresh slots separately after upgrades.

After personally accepting the terms, run only the requested line in the
matching private terminal. An empty event list is valid. A passing unit
result includes the private build, log and reports paths. Look for
`tests/testDebugUnitTest/index.html` under reports if tests ran. A failed
build may have no report. Check stderr for the action, stage, exit code
and up to 12 diagnostic summaries. A timeout (124) requires inspection.

```sh
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android unit
EVE_ANDROID_LICENSE_ACCEPTED=1 starflux-android logs
```

Use fresh 42-file overlays for the guest reading filters and Sky calendar.
Keep existing pairs with their original controls and receipts.
Keep `Edition.kt` and `Reviews.kt` editable. The repeated `adv1` response
in Reviews exercises deduplication separately from Harry’s profile.
All 13 raw JSON files are protected. The protected
`android/artwork.sha256` lists 210 faces and five backs already tracked
under `public/decks-online/previews` in the EVE base. The transaction
copies matching WebPs only into private `app/src/debug/assets` snapshots.
Missing or invalid images use the fallback. Keep artwork out of FLUX,
source exports and release builds. Keep debug APKs private. The
`android/app/src/main/res/raw/free_decks.json` is immutable. Keep it in
each private Gradle snapshot alongside the editable `Decks.kt`. Preserve older pairs. Disconnect physical
devices and keep both trees quiescent. The approved Nix closure and inputs
must already be cached. Each slot needs a private SDK copy and matching
license, API 35 image, warm Gradle cache, debug key, stopped AVD, KVM,
readable procfs, user and network namespaces and pinned rootful Xwayland.
Review the companion guide for provisioning and host checks.

The 136-file workspace inventory is the SHA-256 of Python’s default
`json.dumps(files, sort_keys=True)` encoded as UTF-8 without LF. Keys are
checkout-relative paths and values are lowercase file SHA-256 digests.
Derive it from the fixed Git base with the seven workspace entries overlaid.
The current digest is `3c2134936828eba5170caafbf1fb704fc47507ba8568e57382f2ea7c8adc0072`.
The [Decks review](android-decks-verification.md) records the earlier inventory.

Before evaluating the selected flake, FLUX verifies the ordered mapping,
detached revision, private HOME, receipt and full workspace inventory.
Pinned Python runs the independently hashed original checker with `-IB`
from the selected slot. Only exit zero and the compact baseline digest
plus one LF pass. Normal actions use `--runtime` and check the selected
desktop and STAR/WM peer. Stop uses `--shutdown`, skips app and display
checks and refuses changed launch controls. Leave a refused reservation
for inspection. Keep the trusted original and checkout stable throughout. It passes
the absolute socket and closes stdin. The respective commands run from
the prepared eve-a and eve-b roots.

```sh
nix run --offline --impure --no-update-lock-file --option builders '' --option max-jobs 0 path:./workspace#android-a -- preview </dev/null
nix run --offline --impure --no-update-lock-file --option builders '' --option max-jobs 0 path:./workspace#android-b -- preview </dev/null
```

EVE owns the exclusive lock, loopback namespace, nested graphics, private
ADB, offline build and bounded boot, install, launch and focus checks.
Success requires foreground JSON for `com.mysticaleve.fixture/.MainActivity`,
the matching serial (A 5560, B 5562) and positive emulator PID. The user
handles consent. On failure inspect the reported stage and private logs.
The supervisor remains the parent after the command returns. It holds
`android/.local/{a,b}/preview.started` until shutdown and cleanup. After a
post-start failure use the approved stop line for the still-owned session.
If ownership is stale, ambiguous or missing, stop and inspect the session.
Never retry blindly, remove locks, use host ADB, reset data or kill a
recorded PID. Follow EVE’s operator recovery procedure after normal closure.

To exercise the real reviewed overlays with disposable Git registration,
simulated desktop peers, stand-in Nix and SDK tools and live child processes, run from FLUX

```sh
EVE_CHECKOUT=/home/bstar/projects/EVE/eve-convex nix develop --offline --no-update-lock-file -c python3 -IB scripts/test-prepare-preview.py Preview.test_real_resume Preview.test_android_transaction
```

## Workstation launch

Run from the trusted checkout root in the outer godvii STAR/WM or Hyprland session.
Inspect the parent and check availability without preparing or launching with

```bash
nix run --no-update-lock-file --impure .#preview -- --diagnose --workspace 2
```

On multiple outputs set `STARFLUX_PREVIEW_MAIN` or supply the confirmed
`--main CONNECTOR`. Check the reported inventory against the desktop configuration.
STAR/WM uses the current Wayland display's matching control socket and the
connector's local workspace bank. A same-numbered workspace on a different
output is independent. Recovery selects the same bank only after verifying
the original parent and viewer. No window is moved by slot.

After desktop review, the launch command is

```bash
nix run --no-update-lock-file --impure .#preview -- --launch
```

Choose your main display by number for workspace 2. The terminal lists
connectors, monitor descriptions, geometry and current workspaces when available.
Press Enter, q or Ctrl-C to cancel before preparation. A single usable display
is automatic. With multiple displays, append `--main CONNECTOR` to skip the
prompt or when stdin or stderr is redirected. The launcher rechecks the chosen
display and refuses an occupied workspace or one on another output.

Omit `--launch` for a plan. The wrapper selects workstation mode. The
source-only `--preflight` and manual `--prepare` options belong to the
Python helper. Keep the checkout trusted. The fallback checks the flake
and lock contents and imports only named regular files from a real
`scripts` directory. Runtime uses the packaged copies.

### Trusted viewing on first creation only

**Anyone with trusted same-account viewer access can see the entire nested
flux-a desktop**, including terminals, notifications, secrets and future
windows. View-only limits input through that viewer. It provides no account
isolation. Use only an already trusted account and SSH setup. Keep the
confirmation terminal outside the desktop being shared.

The normal command and GUI create privately. **Online preparation and
first creation** take place in the trusted FLUX root on godvii. The SSH
alias must reach the same machine, account and runtime without interactive
authentication. Allow package evaluation, downloads and builds here.
Keep the result link as a GC root. Record the verified absolute store path
printed by the build and use that exact executable in the outer terminal.

```sh
preview_root=$(nix build --no-update-lock-file --impure --out-link ./result-preview --print-out-paths .#preview) || exit 1
printf '%s\n' "$preview_root/bin/preview"
preview="$preview_root/bin/preview"
"$preview" --prepare-ssh
"$preview" --launch --workspace 2 --share
```

Run each step only after the previous one succeeds. Save the 64 hex digits
printed after `--local-pin` during preparation, outside the shared desktop.
Use the pin from the successful launch only. It authenticates a data file
under `~/.flux-ssh` containing the immutable source and companion paths,
mapping, registration and control fingerprints. Keep the printed `~/.flux-preview-roots-*` directory in place too.
Each explicit shared preparation asks Nix to register fresh output links
for PORT, WM and SCREEN there. Ordinary GC retains their runtime closures
while the links stay registered and intact. Receipts alone provide no root.
Failed or cancelled attempts can leave partial roots. Inspect the exact
printed directory before retiring it after all users of that attempt finish.
Private recovery never recreates links or evaluates a build.

Choose the main display as above. After preparation and the private dry run,
read the warning and type exactly `SHARE flux-a` followed by Enter. Any other
line or EOF cancels before PORT starts. Preparation can leave the approved
trees and mapping. The owner window stays local. PORT requires SSH for both
`--share` and `--view-only`, even though Linux SCREEN accepts local sharing.
FLUX checks the prepared wrapper against the current pins and runtime before
and after confirmation. It starts this command once on the owner’s behalf.

```sh
starport desktop --session flux-a --starflux --share --ssh godvii --remote-executable /home/bstar/.flux-ssh/starscreen
```

Do not run a second creation command. SCREEN routes creation through
`.share-port-flux-a` and observation through `.view-port-flux-a`. The desktop
remains `port-flux-a` and the startup hook receives `--session flux-a`.
Keep relay prefixes out of the mapping and viewer command.

With the existing host relay below already prepared, an already trusted
viewer using the same godvii account runs this from their pinned client.

```sh
starport desktop --ssh godvii --session flux-a --remote-executable /home/bstar/.flux-ssh/starscreen --view-only
```

The controller alone shows **Sharing · N viewers** and **Stop sharing**.
Stopping disconnects viewers and permanently closes viewing for this desktop
instance. The controller can keep working. **Ctrl+Shift+D** detaches only the
current viewer when used by an observer. Controller detach revokes all viewers
and leaves the underlying desktop running privately.

After the controller detaches, explicitly reattach on godvii using the same
display and workspace. If you used **Stop sharing**, detach the controller
first. An existing controller blocks this action.

```sh
read -r -p 'Saved local pin: ' pin
"${preview:?use the saved absolute store launcher}" --reattach-private --workspace 2 --local-pin "$pin"
```

Use the same outer Bash terminal or restore `preview` from the independently
recorded absolute store path. Add `--main DP-1` if that was the original
connector. Never derive the pin from a file found during recovery or run
the private SSH wrapper locally. FLUX compares that wrapper byte for byte
with its expected contents. Missing pins, older sessions without a snapshot,
changed controls, stale wrappers or collected outputs require inspection.
Do not rerun creation or preparation to repair a live session.

**Why direct execution matters.** The previous offline Nix attempt reportedly
showed Git activity. No matching transcript here establishes the Git command,
remote contact, credential use, successful fetch or completed build. Local
Git inspection of a flake checkout is possible. The old `nix run` entry
could evaluate and realize the launcher. In particular, preview embeds the
remote shell’s FLUX package. Its `cargoLock.allowBuiltinFetchGit = true`
and the Git dependency without a Nix output hash in `Cargo.lock` lead the locked nixpkgs
`import-cargo-lock.nix` to call `fetchGit` for `bstar/starcore` at
`15c5cd439a284cd2fbd0fc8ca539077ac2cc6848` with all refs and submodules
enabled. This can involve Git during evaluation, before preview starts.
Cached FLUX vendor and starcore derivations reference an existing source
tree. That establishes local availability at inspection time only.
Resume also explicitly ran Git
(revision, tree, blob and diff checks with protocols and lazy fetch disabled)
and, after viewer exit, ran two legacy `nix-build` commands and a SCREEN
`nix build --offline`. Offline flags alone do not exclude evaluation,
local builds or subprocesses. These are possible causes, not a trace of
the previous invocation.

The direct private command performs no package evaluation, Git, SSH or
companion build. It reads detached HEADs, registration links and saved
control bytes directly, without checking Git index state or executing
checkout code. It still uses local display and executable probes.
This requires the shared reservation and verified placement receipt. FLUX
checks both worktrees and the live desktop binding, then runs only
`starport desktop --session flux-a --attach-only`. Local Kotlin changes stay
in place. The shared reservation remains even after private reattach or a
failed spawn. GUI launch and ordinary `--launch` cannot reuse it. There is
no automatic reconnect or fallback creation. Keep both trees and all markers
if a check fails. Inspect detached sessions separately before first creation,
since the launcher cannot inventory desktops created outside preview.

For synthetic checks on x86_64-linux with the verified cached interpreter,
run from the trusted checkout. These tests use fake display and viewer calls.

```sh
py=/nix/store/d64q19q1xjdwfhqx6czvrjgrhq0n3lcc-python3-3.14.7/bin/python3
"$py" -IB scripts/test-prepare-preview.py LocalOnly
PREVIEW_TEST_PORT= "$py" -IB scripts/test-preview-workspace.py Preview.test_share_first_creation Preview.test_attach_only Preview.test_wrong_child_executable
```

Live SSH and placement still require separate verification.

## First preflight

From a trusted source-only FLUX copy containing the current scripts, lock and agent skill, set `EVE_CHECKOUT` to the canonical absolute path of the trusted original eve-convex checkout. Git flakes omit untracked files and `path:.` copies the entire directory into the store. Exclude credentials, build outputs and private state.

```bash
/nix/store/d64q19q1xjdwfhqx6czvrjgrhq0n3lcc-python3-3.14.7/bin/python3 -IB scripts/prepare-preview.py --preflight --eve "${EVE_CHECKOUT:?set the original checkout path}"
```

Only the checkout path is needed for this first check. On x86_64-linux it uses the exact cached Python and Git outputs of the locked nixpkgs and local Git objects. Success returns `source_only_validated` without launch arguments. The default plan and `--prepare` still require the full remote shell. It needs no real monitor, host name, companion paths, SDK or session mapping. It executes the verified checker and reports the base, counts, replacement names and manifest digest without creating worktrees or running companion builds or launchers.

The trusted FLUX copy must include `scripts/preview-source-pins.json`. It records SHA-256 for the same seven files compared with the immutable source in the remote shell. Review changes to those files before updating their digests. For a lock change, also re-evaluate both store paths from the locked nixpkgs. Missing tools or mismatched bytes fail closed. The source check is mutually exclusive with `--prepare` and exits before any deployment state or build step.

## Workstation plan and preparation

On godvii, enter the full remote shell and supply the actual local values.

```bash
nix develop --offline --no-update-lock-file path:.#remote
args=(--port "$PORT_ROOT" --screen "$SCREEN_ROOT" --wm "$WM_ROOT"
      --eve "$EVE_CHECKOUT"
      --trees "$PRIVATE_PAIR_ROOT" --hyprctl "$PINNED_HYPRCTL"
      --main "$MAIN_CONNECTOR" --description "$MAIN_DESCRIPTION")
python3 -IB scripts/prepare-preview.py "${args[@]}"
# Only after checking the plan and approving creation
python3 -IB scripts/prepare-preview.py "${args[@]}" --prepare
```

The variables stand for operator-supplied approvals. Use canonical absolute local paths without symlinks. Supply the exact main connector and description and the approved Hyprland store executable ending in /bin/hyprctl. The script checks its location and executability. The operator must verify its provenance. The account home comes from passwd. No host discovery, SSH, SDK, license, installation or activation step is involved.

## Inputs and trust

* Use audited companion roots with their own pins and cached dependencies. PORT builds default.nix with `-A named --no-out-link` and expects bin/starport. WM builds default.nix with --no-out-link and expects bin/starwm. SCREEN stages regular files listed in package-files.txt plus the checkout’s flake.nix and flake.lock. Set `--screen-list packaging/package-files.txt` for a nested list. Entries are root-relative paths, one per line. Empty lines and lines starting with # are ignored. SCREEN must list every required module, including src/compositor/nested.rs. The original list stays unchanged. The target is `path:<clean-directory>#starscreen` and must supply bin/starscreen. These no-link defaults apply outside shared creation. Shared creation uses the output links described above.
* The fixed base is `f0d3112d181fe340fdabda8848aa35559def9522`. Review the repository, local filters and build expressions beforehand. Git hooks, replacement objects, global configuration and lazy fetches are disabled. Companion builds disable substituters and remote builders. Use trusted local projects only.
* FLUX hashes the original `workspace/android-preview.py` against `0b6c99b4dbc8b180049cbede9323defceb97e7504b06aaf20c1a24b658936d57` before running those bytes with isolated pinned Python at the original root. Both commands must succeed. `--json` supplies the flat 42-path lowercase SHA-256 map directly. `--list` must match in 42 ASCII lines. Sky also uses protected `calendar.json`, identical to `ios/App/PreviewFixtures/sky.getRetrogradeCalendar.json` at the fixed base. Earlier Forecast, Sky and You additions were `android/app/src/main/res/raw/{monthly,events,cycle}.json`. These match the iOS fixtures `sky.getSignForecast.json`, `sky.getMajorAstrologyEvents.json` and `sky.getRetrogradeCycle.json` respectively under `ios/App/PreviewFixtures/` at the fixed base. Use a fresh destination for a new manifest. Preserve older trees and mappings. FLUX checks and reports the SHA-256 of compact, sorted JSON (`60ca9fa7da421e2ba1e799ad2a8eccc63ef536dc9931b1b27093788beffa8ac5`). The reviewed raw `--json` output including its final newline hashes to `660884efd8ee6f25021809d036bfe9082ee97692fb48e7ebdabb9da1ad55cab6`. No manual JSON or checker copy is needed. Keep all sources unchanged.
* Exactly 40 paths must be new. Only `workspace/flake.nix` and `workspace/flake.lock` may replace tracked files. Each fresh destination must match the base blobs before replacement. The two detached trees intentionally show two unstaged replacements and 40 new files each. The original checkout stays untouched apart from Git worktree registration.
* PRIVATE_PAIR_ROOT must be new or previously prepared by this command. Its existing parent must be owned by the account and protected against other writers. Keep the pair and ~/.flux-pair separate from each other and all source roots.

## Results and recovery

The default plan checks local paths, pins, revision and reviewed bytes. It runs the same checker as preflight and skips companion builds and full worktree verification. Preparation rechecks source bytes, builds companions, locks the private state directory and creates detached eve-a and eve-b under the private root. Each overlay is independent. On retry, already overlaid files must match the verified bytes. Git worktree registrations share the source object database. This isolates files and session paths, without providing a security boundary between processes running under one UID.

The final 0600 sessions.json in the 0700 ~/.flux-pair contains only host godvii and the ordered flux-a and flux-b triples with project eve. The returned JSON argv runs the current preview checker for flux-a in the same shell. The workstation wrapper accepts `--workspace N` and defaults to 2. The vector omits --launch. Desktop, display, Android and application readiness remain unverified until separately checked.

Retry with identical arguments and manifest bytes. The private receipt permits resuming missing trees or files before mapping publication. A mapped pair requires both complete trees. Foreign files, stale session state, invalid Git registration, missing receipt or interrupted temporary files can require manual inspection. Nothing is pruned or reset. Published mappings are never replaced. Avoid concurrent edits or other worktree operations during preparation.

Run `python3 -IB scripts/test-prepare-preview.py` with the pinned Python above for the temporary Git fixtures and simulated companion builds.

## Verification boundary

Workspace 2 remains unlaunched. The returned dry-run command validates the companion outputs plus the remote shell’s FLUX and desktop-start helper. The launcher sets `STARPORT_BIN`, `STARSCREEN_BIN`, `STARWM_BIN`, `STARFLUX_BIN` and `STARFLUX_DESKTOP_START_BIN`. Only explicit `--launch` or `--reattach-private` may dispatch or start the viewer. Real cached builds, display placement and the nested desktop chain still need verification.

The SDK-free model entry point in the overlaid eve tree is `workspace#android-model`. Android compilation, operator license review, KVM access, acceleration and device tests remain separate. See the [portfolio handoff](portfolio-brief.md) for sharing and SSH acceptance.

## Prepare the named SSH desktop launcher

On godvii as bstar, review the host checkouts and their locks first. From the
trusted STAR/FLUX root, explicitly prepare the host launcher with

```sh
nix run --no-update-lock-file --impure .#preview -- --prepare-ssh
```

This uses the same named PORT, package-listed SCREEN, WM and locked FLUX
outputs as preview. It atomically writes or refreshes only the private
launcher `/home/bstar/.flux-ssh/starscreen` in its own directory (both
mode 0700). It does not prepare the A/B trees, change sessions.json, start
a viewer or require an outer display. Prepare the approved pair separately
before creation. The launcher is not a Nix GC root. Repeat preparation after
updates or collection of any referenced output.

Both preparation and the host SSH login must use the same absolute, canonical,
user-owned 0700 XDG_RUNTIME_DIR. Missing, changed or unsafe runtime directories,
conflicting explicit binary pins, missing outputs and shadowed tools fail
closed. The launcher uses the account home, the pinned shell, the full
STARFLUX_REMOTE_PATH and the same controlled PATH and STARSCREEN_PORT_PATH
as local preview. It discards inherited display and IPC routing and passes
the relay arguments unchanged to the pinned host SCREEN. Do not forward
client environment overrides or derive the host path from a local binary.

For a prepared shared preview use the viewer command above. A separate
SSH controller creation bypasses preview placement and confirmation and
can conflict with its reservation. For a known private session only, the
owner can reconnect after detaching with

```sh
starport desktop --ssh godvii --session flux-a --remote-executable /home/bstar/.flux-ssh/starscreen --attach-only
```

Optional `--ssh-config FILE`
selects a client configuration. PORT forwards the same SSH options and
mode to `starscreen --port NAME`. Reattach without the creation hook.
SCREEN sends `--graphical-relay` over SSH. Preserve literal `~` and
`:starscreen-starflux:` directory values. Observer attaches and ordinary
CORE attach retries omit `--directory`.
