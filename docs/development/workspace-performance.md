# Matched development workloads

Run only on request. The timer runs inside the selected FLUX terminal on
the execution host. It excludes opening the shell, SSH setup, typing and
screen delivery. This is a small Rust edit loop, not a FLUX rebuild.

## Collect a pair

1. Open one local FLUX workspace and one on the authorized SSH host. Use
   the same clean FLUX revision and locked shell in each. Verify
   `type -a python3 cargo rustc cc` against the shell inputs and compare
   compiler versions. Use a clean /tmp without ancestor Cargo overrides.
2. Assign a numeric pair ID to one agreed set of conditions. In private
   notes record hardware, architecture, power mode, storage backing /tmp,
   available cores and memory, other work, desktop size and scale, active
   clients, emulator state and cache preparation. Hold these constant
   except for the variable under study. Record unavoidable host differences.
   Use idle for no concurrent work or paired for the same second active
   workload on both sides. The labels are operator declarations. Never reuse
   an ID for differing conditions. Alternate run order across pairs.
3. From the FLUX root on each host run the following, choosing a new private
   destination outside source control on each run.

```sh
nix develop --no-update-lock-file -c python3 -IB scripts/bench-workspace.py run --pair 41 --load idle --count 30 /tmp/flux-41.json
```

4. Keep results private. There is no upload. With authorization bring the
   two JSON files to one host under distinct names. Run from the same revision.

```sh
nix develop --no-update-lock-file -c python3 -IB scripts/bench-workspace.py compare /tmp/local-41.json /tmp/remote-41.json
nix develop --no-update-lock-file -c python3 -IB scripts/test-bench-workspace.py
```

The first file is the baseline. Compare medians and tails side by side.
The reader checks runner and lock digests, workload, state, count, load,
target revision and pair ID. It cannot verify your private notes. Reject
a pair if those differ unexpectedly. Preserve failed reports and investigate
before repeating both sides. Never discard slow observations.

Each cycle creates a dependency-free crate with fresh target and Cargo
home, builds and tests it offline with one job, then changes the function
and assertion and repeats against the same incremental artifacts. Only
the temporary crate is edited. Fresh means empty project artifacts, with
unknown OS cache and already provisioned Nix tools. Incremental means one
successful preceding build and test. A failed fresh attempt skips its edit.
Setup and cleanup are outside the timing window.

## Separate Android runs

Only in an authorized mapped desktop with its selected HOME and trusted
FLUX remote shell, verify the worktree binding and clean target revision
first. Follow the [portfolio setup](portfolio-brief.md) for manual licensing,
provisioning and device ownership. Check matching target locks, dependencies,
API, image, acceleration, data and Gradle state. Supply the verified 40-digit
lowercase commit in TARGET_REVISION. From the FLUX root run

```sh
nix develop --no-update-lock-file .#remote -c python3 -IB scripts/bench-workspace.py run --authorized-android unit --target-revision "$TARGET_REVISION" --pair 42 --load idle --count 20 /tmp/unit-42.json
```

Use instrument with a separate pair only on a ready authorized test device.
Instrumentation can change device data. The runner invokes only the pinned
starflux-android unit or instrument action, with closed stdin. It never
provisions, accepts licenses, edits target sources, starts or stops emulators.
Normal build outputs and caches can change. Time includes wrapper and Nix
overhead. Cache state is uncontrolled, even after a successful action.
Repeat the same preparation on both sides. Do not label repeats cold or
assume Gradle reran cached tests. Skip comparison if preparation is unknown.

## Read the results

Private new files (0600) contain numeric samples and matching metadata.
Child output is discarded. A failed action exits nonzero after recording
the attempt. Completed loops per second divides successes by total measured
attempt time including failures. Successful samples give n, median and
nearest-rank p95 for monotonic wall and phase times, summed waited child
user plus system CPU milliseconds and largest child peak RSS in Linux KiB.
Small samples give unstable tails. RSS is not summed concurrent memory.
Detached daemons, Nix services, GPU, emulator and desktop resource usage
may be outside child accounting. Collect separate synchronized host profiles
if needed. Missing evidence stays unknown.

## Observe the client separately

Use the corresponding pinned STAR/PORT build on the client with
`starport desktop --session NAME [--ssh HOST] --measure`. Omit the bracketed
option locally and supply it remotely. Keep client, codec, content, scale,
controller role and window sizes matched. Repeat isolated keystrokes with a
visible response on a quiet desktop, then separately repeat a resize from
1920x1080 to 1280x720 and back. Verify actual dimensions and click alignment.
Record PORT's changed-paint and resize observations separately for each leg,
including counts, missed responses, median and p95 where available.

A changed paint after input can be unrelated animation. Identical frames may
produce no change. Resize requests can coalesce during a drag. Client paint
timing does not establish physical presentation or input causality. Neither
these intervals nor command durations isolate network latency. Do not infer
native parity, sustained delivered FPS or display latency from build results.
