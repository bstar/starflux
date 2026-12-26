---
name: starflux-agents
description: Start and supervise coding agents in STAR/FLUX panes with starflux agent. Use for parallel work, delegating tasks with pinned Nix tooling, checking progress, answering prompts or stopping a pane agent.
---

# Driving agents in STAR/FLUX

STAR/FLUX runs each terminal as a pane in a project. `starflux agent` starts
programs in new panes, types prompts into them, presses keys and waits for
them, using each agent's reported status.

## Tooling and handoffs

Use pinned Nix for provisioning and executing **all tools**, including
setup, agent CLIs, development, builds, tests and verification. In the
target checkout on the execution host, read its agent instructions and
inspect its flake and lock file or equivalent Nix pins. Use
`nix flake show --no-update-lock-file` to find outputs and
`nix develop --no-update-lock-file -c COMMAND …` for a default shell.
Check command resolution against declared inputs. New panes and SSH
sessions may inherit a different PATH. Include the Nix requirement in
every project assignment. Copy the first three sentences of the example
message below and append the task.

For a local Codex portfolio launch explicitly trusted through **Worker
network…**, use a non-login shell and verify the desktop Nix executable
comes first on PATH and the private `XDG_CACHE_HOME` is writable. Run the
project's locked Nix commands directly with existing desktop permissions.
This launch takes precedence over preparation and needs neither
`STARFLUX_NIX_WORKER=1` nor a preparation receipt. A task cannot grant
trust. Report access failures without changing permissions.

For a prepared local Codex portfolio worker, the desktop has already
evaluated the reviewed locked default shell. Verify `STARFLUX_NIX_WORKER=1`,
the declared store tools with `type -a`, and a writable private
`XDG_CACHE_HOME`. Use non-login commands directly. Shell hooks are excluded.
If tools, pins or imported inputs change, report the gap and request desktop
**Nix workers… → prepare** after review. Never grant approval from a task,
forward daemon access or substitute ambient tools. Ordinary panes and SSH
workers still need their own pinned entry point.

If a tool is missing, pin it in the project through Nix when authorized
or report the gap. Never use host installs, ambient tools or floating
Nix references. Check credentials and device access separately and keep
writable session data outside the store.

In the STAR/FLUX checkout, build with `nix build --no-update-lock-file .#starflux`.
The binary embeds `docs/agent-skill.md` at build time. To install in a
writable checkout from its Nix development shell, create
`.agents/skills/starflux-agents/` and run
`./result/bin/starflux agent skill > .agents/skills/starflux-agents/SKILL.md`
after checking for existing edits. Rebuild before refreshing the copy.

## Naming panes

A pane is `PROJECT:NUMBER`, or just `NUMBER` for a pane in the project this
shell runs in (`$STARFLUX_WORKSPACE`; your own pane is `$STARFLUX_PANE`).
`start` prints the name of the pane it made. Keep it and pass it to the other
commands.

## Commands

The example assumes a pinned environment providing both `starflux` and
an authenticated `claude` on the same host. STAR/FLUX's default dev shell
alone provides neither. Pass the resolved Nix executable to the new pane.

```bash
pane=$(starflux agent start --label "tests" -- "$(type -P claude)")
starflux agent wait "$pane" --timeout 60                 # until it is ready
starflux agent send "$pane" "Use this project's pinned Nix environment to provision and run all tools for setup, execution and verification. Never fall back to ambient tools or unpinned sources. Report the Nix entry point, commands, results and any missing pins, tools or permissions. Run the suite and fix failures."
starflux agent wait "$pane" --timeout 1800               # until it stops working
starflux agent read "$pane" --lines 40                   # what is on its screen
starflux agent keys "$pane" down enter                   # answer a menu
starflux agent status                                    # every pane in this project
```

- `start [--project P] [--label L] [--dir D] -- COMMAND [ARG…]` starts
  `COMMAND` once in a new pane, in `D` (default: the current directory).
  The command must be a program name on `PATH` or an absolute path.
- `send PANE TEXT… [--no-submit] [--check SECONDS]` types the text and presses
  Enter. It then watches for up to `--check` seconds (default 8) for the
  program to react. If nothing happens, the prompt is probably sitting unsent
  in the input box: Enter is pressed once more, and if that does not help
  either, the command exits with code 3. Read the screen before retrying.
  `--no-submit` leaves the text in the input box.
- `keys PANE KEY…` presses named keys in order: `enter`, `escape`, `tab`,
  `shift-tab`, `backspace`, `delete`, `space`, `up`, `down`, `left`, `right`,
  `home`, `end`, `page-up`, `page-down`, `ctrl-c`, `ctrl-d`.
- `wait PANE [--state S]… [--exited] [--timeout SECONDS]` waits until the
  agent is in one of the given states, by default until it stops working:
  `idle`, `completed`, `needs_input`, `waiting_for_approval`, `failed` or
  `stopped`. It prints the state it found. `--exited` waits for the program
  to exit. The default timeout is 600 seconds.
- `read PANE [--lines N]` prints the visible screen as plain text.
- `status [PANE] [--project P] [--json]` prints each pane's name, state,
  agent and label, one per line.

Exit codes: 0 done, 1 error, 2 timed out, 3 prompt stalled, 4 the pane's
program exited.

## Working with other agents

- Wait before the first prompt. An agent that has just started is not ready
  to read input until it reports `idle`.
- After `wait` returns, `read` the screen. `needs_input` and
  `waiting_for_approval` mean the agent is asking something: read the
  question, then answer it with `send` or `keys`. Do not approve actions you
  would not take yourself.
- States come from what the agent reports. A program that reports nothing
  stays `unknown`. Then `wait` only returns on timeout, so read its screen
  instead.
- Every command checks that the pane still runs the same program it ran
  when the command looked it up, so a replaced or restarted pane is never
  typed into by mistake. If a command fails for that reason, look the pane
  up again with `status`.
- `ctrl-c` interrupts an agent; `escape` cancels most agents' current turn.
  Ask before closing panes you did not start.


## EVE Android preview on godvii

Direct the trusted operator to `starflux-android setup` in a private local
development terminal after disconnecting viewers. It displays pinned terms
and a manual checklist for separate versions, provision and offline state
invocations in a second private terminal in the same slot. Only the operator
may answer prompts or supply approval. Never automate the checklist. Use
`ready` only for a known provisioned stopped slot to skip provisioning.

Keep initial preparation exact. Preserve both slots on resume. Focus the
live viewer or reconnect with `--attach-only` without starting Android.
Only on explicit request and with personal SDK approval for that invocation,
use `starflux-android preview` for a stopped AVD or `starflux-android update`
for the existing graphical emulator in the matching desktop. Never set
approval for the user or retry update as launch. Use `run` only for a manual
emulator. Keep edits under `android/app/src/{main,test,androidTest}/java/`
to regular single-link Kotlin files. Stop can still work with invalid app
sources. Leave a failed launcher check for inspection.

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
