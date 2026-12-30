# Moving to project folders

Use [Open folder](categories.md) on the parent directory of related projects.
The old planner and worker controls are retired. Saved terminals and native
conversation references stay on disk. A legacy planner is never relaunched as a
more privileged development agent. Finish any existing delegated work before
retiring an older running build.

Use the folder’s [Plans](project-plan.md) to discuss a proposed direction
with an agent or bring in a document. **Tasks** keeps a separate queue.
Existing terminals can be linked to a task without launching a process
or sending a prompt.

The sidebar shows only named chats under each folder. Older terminals with
automatic titles are in the folder’s **⋯ → Other terminals** menu. Select
one and press **Ctrl+B**, then **r**, to give it a name and show it in the
sidebar. Its running process and history stay attached.

For direct EVE previews, right-click the sidebar background and select
**EVE preview…**. The placement checks and reviewed source manifest still apply.
Read the last local receipt with `python3 -IB scripts/preview-status.py --launch-status`
in the locked shell. A placement receipt does not verify application behavior.

Remote owners can grant an interactive [STAR/PORT connection](machines.md).
