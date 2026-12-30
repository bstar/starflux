# Git worktrees

Press **Ctrl+B**, release it, then **Shift+W** to open the repository’s worktree
picker. It lists the primary checkout and linked worktrees together with their
branches, paths and lock states. Select a worktree to open its containing folder
or inspect removal options. Missing and prunable entries remain visible.

## Create and open

Choose **Create & open worktree…**, enter a new branch name and an optional path/base. A blank path creates a sibling of the primary checkout with a name derived from the repository and branch. A blank base uses HEAD. The parent directory must already exist; an existing destination is rejected. Creation uses `git worktree add -b` at a verified commit and never resets another checkout, copies uncommitted edits, stashes changes or overwrites an existing branch.

A worktree inside a registered folder joins the project map. Opening it
refreshes the map and returns to the folder’s sessions without starting a
shell in the checkout. You can copy the checkout path or full HEAD commit
ID from the worktree menu.

A standalone worktree outside your folders can be opened as a separate
folder. Reopening it keeps the saved sessions and terminal processes.
Only the requesting view switches. If you navigate elsewhere during creation,
STAR/FLUX reports the result and keeps your selection.

## Remove

The linked worktree menu offers **Lock worktree** and **Unlock worktree**. The picker refreshes after the operation and keeps the same checkout selected when it is still present. If a lock changed elsewhere, the picker reports the conflict and shows its current state. Locking protects the checkout from Git pruning and removes the removal action until you unlock it.

Choose a linked worktree, then **Remove worktree…** and type **REMOVE**. Canceling keeps it intact. Removal retains the branch and committed work.

Removal checks the repository identity, host boot identity, directory device/inode, HEAD, branch, lock state and availability against the displayed reference. If any changed, refresh the picker and review the new reference. The primary/bare worktree and locked worktrees cannot be removed. Missing entries require explicit Git repair/pruning. A detached checkout whose commit is not retained by any named ref must first be given a branch/ref.

The checkout must be clean, including untracked **and ignored** files. Ignored build outputs can therefore block removal. STAR/FLUX does not force removal, delete branches, reset files, stash changes or recursively delete directories itself; Git performs its final checks too.

Terminate the worktree's terminals explicitly before removal. A live or uninspectable managed terminal blocks it. The host also checks accessible current-user process working directories, executables and open file descriptors beneath the worktree. Running apps/editors can block removal, and a recent App Space launch is treated as pending for 30 seconds. Close the using programs and retry; the removal action does not stop them for you.

During removal, managed projects cannot start new terminals or request an app launch. If Git/SSH returns an uncertain outcome, associations remain pending until a fresh host list establishes whether the original directory still exists. Reopening/refreshing can resolve a pending association; it never blindly repeats deletion. After successful removal, associated projects leave the catalog, their records remain on disk, and views showing them return to their repository project. Other projects and App Space workers are retained.

## Automation and metadata

The [automation API](automation.md) adds:

| Method | Parameters |
| --- | --- |
| `worktrees.list` | `project`; returns repository identity and opaque worktree references |
| `worktrees.create` | `project`, new `branch`, optional `path` and `base`; returns a `target` without opening a project |
| `worktrees.open` | Opens the folder for a complete `target` from `project` and returns the folder ID, directory and optional worktree origin. |
| `worktrees.set_lock` | `project`, complete fresh `target`, `locked`, optional single-line `reason` when locking; returns the updated `worktree` reference |
| `worktrees.remove` | `project`, complete fresh `target`, `confirm: "REMOVE"` |

Writes use the API's durable operation UUID/retry rules. Pass targets through unchanged from a fresh list/create result; a stale target is rejected. Creation and opening are separate API operations, while the UI combines them explicitly.

The API reports confirmed host refusals with codes such as `stale_worktree`, `locked_worktree` and `dirty_worktree` and an outcome of `not_applied`. Uncertain Git or transport failures keep the `unknown` outcome. Refresh the catalog before issuing a new operation after an uncertain result.

Associations are private `PROJECT.worktree.json` files beside project metadata. They record the origin, host, target identity and active/pending/removed state. Repository operations are serialized by a host-side lock in the common Git directory, with controller-side association locks as well. Existing terminal/app startup paths remain unchanged for projects with no worktree association.
