# Project management

One project can coordinate several other projects in the same STAR/FLUX session.
For example, STAR/WM can manage STAR/AMP and STAR/FOLD while each keeps its own
terminals, agents, repository and portfolio.

## Start and follow the work

1. Right-click the project that will manage the work and choose **Manage projects…**.
2. Choose **Add managed project…**, then pick a project. Repeat for each participant.
3. Reopen **Manage projects…** to see the group. Select a project to open it,
   jump to its manager, or change its review state. You can also right-click
   a child project and choose **Managed project…**.

Active teams appear above your portfolios in the sidebar. Each team lists the
manager first, followed by its open projects in their existing order. Collapse
the team to save space or open its menu to manage membership. Projects appear
only once. Their saved portfolio assignments stay intact, so removing a project
or ending management puts it back in its original portfolio.

The manager's sidebar row shows the group size and ready count. A child row
shows the manager as **Mgr STAR/WM**, for example. Narrow rows shorten or hide
the status to keep the manager visible. The group menu shows the current agent
activity when opened.
An error, question, approval request or working agent takes precedence over the
review label there. The ready count always reflects the explicit review state.

Choose **Mark ready for review** when a deliverable is available. Choose
**Return to active** for another round. An idle terminal never marks a project
ready. The relationship and review state survive reconnecting, changing the
project label, moving between portfolios and hiding a project in one window.

A project can have one manager. Managers cannot themselves be managed.
Choose **Remove from management** to release one project or **End management…**
and confirm to release the entire group. Removing the last child also ends
management. These controls only change the relationship and review state.
They never send agent prompts, grant permissions, close terminals or stop jobs.

## Command line

Use project IDs from the [automation API](automation.md) method `projects.list`.
For example, with project IDs `wm`, `amp` and `fold` run the following commands
as work advances.

```sh
starflux manage add wm amp fold
starflux manage review wm amp
starflux manage show fold
starflux manage active wm amp
starflux manage remove wm fold
starflux manage end wm
```

Each command prints the session, revision, manager ID and members as JSON.
`show` accepts either the manager or a member. An unassigned project returns
a null manager and an empty member list. A batch that includes an unavailable
or conflicting project leaves the whole group unchanged.
