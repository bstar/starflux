---
name: starflux-agents
description: Start, prompt and supervise other coding agents in STAR/FLUX panes from the shell with `starflux agent`. Use when asked to run work in parallel agents, hand a task to another agent, or check on, answer or stop an agent running in a STAR/FLUX pane.
---

# Driving agents in STAR/FLUX

STAR/FLUX runs each terminal as a pane in a project. `starflux agent` starts
programs in new panes, types prompts into them, presses keys and waits for
them, using each agent's reported status. Install this text as a skill with
`starflux agent skill > .agents/skills/starflux-agents/SKILL.md`.

## Naming panes

A pane is `PROJECT:NUMBER`, or just `NUMBER` for a pane in the project this
shell runs in (`$STARFLUX_WORKSPACE`; your own pane is `$STARFLUX_PANE`).
`start` prints the name of the pane it made. Keep it and pass it to the other
commands.

## Commands

```sh
pane=$(starflux agent start --label "tests" -- claude)   # new pane in this project
starflux agent wait "$pane" --timeout 60                 # until it is ready
starflux agent send "$pane" "Run the test suite and fix failures"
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
