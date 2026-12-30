const priorityNames = ["Urgent", "High", "Normal", "Later"];
const opt = (value, name, active, disabled = false) =>
  `<option value="${esc(value)}" ${String(value) === String(active) ? "selected" : ""} ${disabled ? "disabled" : ""}>${esc(name)}</option>`;
const priority = (t) =>
  `<span class="priority p${t.priority}" title="${priorityNames[t.priority]} priority">P${t.priority}</span>`;
function taskMatch(t, q) {
  return [t.title, t.key, t.milestone, t.project, token(t), t.brief, t.acceptance, t.hold]
    .join(" ")
    .toLowerCase()
    .includes(q.toLowerCase().trim());
}
function filtered() {
  return s.tasks.filter(
    (t) =>
      (u.group === "All" || u.group === t.milestone) &&
      (u.filter === "All" ||
        u.filter === status(t) ||
        (u.filter === "On hold" && hold(t)) ||
        (u.filter === "Selected" && u.mark.has(t.key))) &&
      taskMatch(t, u.q),
  );
}
function taskRows(ts) {
  let prev = "";
  return (
    ts
      .map((t) => {
        const bar = t.milestone !== prev ? `<div class="group-h">${esc(t.milestone)}</div>` : "";
        prev = t.milestone;
        return `${bar}<div class="task-row ${u.task === t.key ? "chosen" : ""}" id="task-${esc(t.key)}">
 <label><input type="checkbox" data-mark="${esc(t.key)}" aria-label="Select ${esc(t.title)}" ${u.mark.has(t.key) ? "checked" : ""}></label>
 <button ${attr("task", t.key)} aria-pressed="${u.task === t.key}"><span class="fill"><strong>${esc(t.title)}</strong><small>${priority(t)} <span class="mono">${esc(t.key)}</span> <span class="muted-text">${esc(scope(t))}</span> ${hold(t) ? '<span class="hold-label">Hold</span>' : ""}</small></span><span class="end">${badge(status(t))}</span></button></div>`;
      })
      .join("") || blank("No tasks match", "Try another status or clear your search.", "tasks")
  );
}
function tasksView() {
  const list = filtered(),
    counts = tally(),
    marked = [...u.mark].map(task),
    isNew = marked.some((t) => !t.created),
    holds = s.tasks.filter(hold).length;
  if (!list.some((t) => t.key === u.task)) u.task = list[0]?.key || "";
  const filters = [
    ["All", `All states (${s.tasks.length})`],
    ...Object.keys(counts).map((k) => [k, `${k} (${counts[k]})`]),
    ["On hold", `On hold (${holds})`],
    ["Selected", `Selected (${marked.length})`],
  ];
  const actions = !s.approved
    ? btn("Review analysis", "page", "analysis", "btn primary", "analysis")
    : assignButton();
  const bar = marked.length
    ? `<div class="selection">${btn("Clear", "clear", "", "textbtn", "cross")}<b>${marked.length} selected</b><span class="edge"></span>${!s.approved ? `<small>Approval required</small>` : isNew ? btn("Create selected", "create", "", "btn primary mini", "plus", !canWrite()) : btn("Review assignment", "assign", "selected", "btn primary mini", "agents", !canWrite())}</div>`
    : "";
  return `${banner("Tasks", `${s.tasks.length} in plan  /  ${s.tasks.filter((t) => t.created).length} in queue  /  ${holds} on hold`, actions)}
 <div class="columns tasks"><section class="panel task-browser">
 <div class="filter-bar">${searchField("task-filter", u.q, "Search tasks, keys or projects")}<div class="filters"><select id="task-group" aria-label="Milestone">${opt("All", "All milestones", u.group)}${s.groups.map((m) => opt(m, m, u.group)).join("")}</select><select id="task-status" aria-label="Task status">${filters.map(([v, x]) => opt(v, x, u.filter)).join("")}</select></div></div>
 ${bar}<div class="bulk"><span>${count(list.length, "match", "matches")}</span><span class="edge"></span>${btn("Select results", "selectall", "", "textbtn", "", !list.length)}${btn("Reset filters", "resetfilter", "", "textbtn")}</div>
 <div class="task-list">${taskRows(list)}</div></section>
 ${task(u.task) ? inspector(task(u.task)) : `<div class="panel">${blank("No task selected", "Clear the filter to see all tasks.", "tasks")}</div>`}</div>`;
}
function showCurrentTask() {
  const list = $(".task-list"),
    el = $(".task-row.chosen");
  if (!el || !list) return;
  const d = el.getBoundingClientRect().top - list.getBoundingClientRect().top;
  if (d < 0 || d + el.offsetHeight > list.clientHeight)
    list.scrollTop += d - Math.max(0, list.clientHeight / 3);
}
function linkList(keys, n) {
  return `<div class="links">${keys.length ? keys.map((k) => `<button ${attr(task(k).external ? "external" : "task", k)}><span class="little ${tone(status(task(k)))}"><i class="dot"></i></span><span>${esc(task(k).title)}</span><small>${esc(status(task(k)))}</small>${icon("right", 14)}</button>`).join("") : `<p class="muted-text">${esc(n)}</p>`}</div>`;
}
function inspector(t) {
  const r = assigned(t),
    closed = !r && s.runs.some((a) => a.key === t.key && a.active && !alive(a)),
    st = status(t),
    canCreate = s.approved && !t.created,
    conflict = st === "Ready" ? overlap(t) : null;
  const cta =
    !s.approved && !t.created
      ? btn("Review analysis", "page", "analysis", "btn primary", "analysis")
      : canCreate
        ? btn("Create task", "create", t.key, "btn primary", "plus", !canWrite())
        : r
          ? btn("View agent", "openrun", r.id, "btn primary", "agents")
          : st === "Ready"
            ? btn("Assign agent", "assign", t.key, "btn primary", "agents", !canWrite() || !!conflict)
            : "";
  return `<section class="panel inspector right-rail"><div class="inspect-content"><div class="spread"><div class="meta">${priority(t)}${effectiveRank(t) < t.priority ? pill("Effective P" + effectiveRank(t)) : ""}<span class="mono">${esc(t.key)}</span>${t.created ? pill(token(t)) : ""}</div>${badge(st)}</div>
 <h2>${esc(t.title)}</h2>
 <div class="meta location">${icon("folder", 15)} ${esc(scope(t))}<span>·</span>${esc(groupCode(t))}</div>
 <div class="tools">${cta}${btn("Ticket", "board-ticket", t.key, "btn", "board")}${btn("Dependencies", "maptask", t.key, "btn", "map")}${btn("L" + t.line, "line", t.line, "btn", "plan", t.stale)}${(r || closed) && !t.done ? btn("Add agent", "assign", t.key, "btn", "plus", !canWrite() || !s.slots) : ""}</div>
 ${hold(t) ? `<div class="decision"><h3>${icon("lock")}Owner decision</h3><p>${esc(t.hold)}</p>${t.created ? btn("Record decision", "release", t.key, "btn mini", "", !canWrite()) : "<small>Create this task before recording a decision.</small>"}</div>` : ""}
 ${closed && !t.done ? box("This task is linked to a closed chat. Unlink it in STAR/FLUX Tasks or add a new agent with a distinct focus.", "soft", "history") : ""}
 ${t.stale ? box("This reference belongs to another document revision.", "warn", "warning") : ""}
 ${t.created && !t.proposal ? box("This queue entry is from an earlier breakdown.", "soft", "history") : ""}${conflict ? box("Overlaps " + conflict.title + ". Wait for that run to close before assigning this path.", "warn", "warning") : ""}
 <div class="block">${label("Brief")}<p>${esc(t.brief)}</p></div>
 <div class="block">${label("Acceptance tests")}<p>${esc(t.acceptance)}</p></div>
 <div class="block">${label("Prerequisites · " + (t.needs.length - needs(t).length) + " of " + t.needs.length + " done")}${linkList(t.needs, "No prerequisites.")}</div>
 <div class="block">${label("Direct dependents · " + t.after.length)}${linkList(t.after, "No dependent tasks.")}</div>
 ${s.runs
   .filter((a) => a.key === t.key && !alive(a))
   .map((a) => btn("Chat " + a.pane + " history", "openrun", a.id, "btn", "history"))
   .join("")}</div></section>`;
}
function via(t, side) {
  const a = new Set();
  function walk(node) {
    for (const k of node[side]) {
      if (a.has(k)) continue;
      a.add(k);
      walk(task(k));
    }
  }
  walk(t);
  return a;
}
function mapNode(t, focus = false) {
  return `<button class="map-node ${focus ? "focus" : ""} ${tone(status(t))}" ${attr(t.external ? "external" : focus ? "task" : "maptask", t.key)}><span class="spread"><span>${esc(groupCode(t))} · ${esc(t.key)}</span>${priority(t)}</span><strong>${esc(t.title)}</strong><div class="node-f">${badge(status(t))}${hold(t) ? icon("lock", 14) : ""}<span class="edge"></span>${icon(focus ? "open" : "right", 14)}</div></button>`;
}
function mapView() {
  if (!s.tasks.length)
    return blank("No dependencies yet", "They will appear here as proposals arrive.", "map");
  const t = task(u.task) || s.tasks[0],
    up = via(t, "needs"),
    down = via(t, "after");
  u.task = t.key;
  const col = (title, list, empty, kind) =>
    `<div class="tree-col ${kind}">${label(title + " · " + list.length)}<div class="node-pack">${list.map((k) => mapNode(task(k))).join("") || `<span class="no-edge">${empty}</span>`}</div></div>`;
  return `${banner("Dependencies", "Select a task to follow its direct links. Open the center task for details.", btn("View task", "task", t.key, "btn", "open"))}
 <section class="panel map-space"><div class="panel-head map-select"><select id="focus-task" aria-label="Focus task">${s.tasks.map((a) => opt(a.key, groupCode(a) + " · " + a.title, t.key)).join("")}</select><span class="edge"></span><span class="secondary">${up.size} upstream  /  ${down.size} downstream</span></div>
 <div class="tree"><svg id="wires" aria-hidden="true"></svg>${col("Requires", t.needs, "No prerequisites", "upstream")}<div class="tree-col center">${label("Selected task")}<div class="node-pack">${mapNode(t, true)}</div></div>${col("Unlocks", t.after, "No direct dependents", "downstream")}</div></section>
 <section class="panel grid-panel"><div class="panel-head"><h2>${icon("layers", 18)}All milestones</h2><span class="edge"></span><span class="secondary">One square per task</span></div>
 <div class="map-legend"><span class="outline-key">Selected</span><span class="square-key">Connected</span><span class="square-key dim">Other tasks</span></div>
 ${s.groups
   .map((m, j) => {
     const arr = groupTasks(m);
     return `<div class="matrix"><button class="matrix-name" ${attr("milestone", j)}>${esc(m)}</button><div>${arr.map((q) => `<button class="sq ${tone(status(q))} ${t.key === q.key ? "focus" : up.has(q.key) || down.has(q.key) ? "linked" : "faint"}" ${attr("maptask", q.key)} title="${esc(q.title + " · " + status(q))}" aria-label="${esc(q.key + " · " + q.title + " · " + status(q))}"></button>`).join("")}</div><small>${arr.filter((q) => q.done).length} / ${arr.length}</small></div>`;
   })
   .join("")}</section>`;
}
function queueMap() {
  requestAnimationFrame(() => {
    const svg = $("#wires"),
      focus = $(".tree .focus");
    if (!svg || !focus || innerWidth < 801) return;
    const base = svg.getBoundingClientRect(),
      mid = focus.getBoundingClientRect();
    const wire = (node, from) => {
      const rect = node.getBoundingClientRect(),
        a = from ? rect : mid,
        b = from ? mid : rect;
      const x1 = a.right - base.left,
        x2 = b.left - base.left,
        y1 = a.top + a.height / 2 - base.top,
        y2 = b.top + b.height / 2 - base.top,
        x = (x2 + x1) / 2;
      return `<path d="M${x1} ${y1} C${x} ${y1},${x} ${y2},${x2} ${y2}" fill="none" stroke="currentColor" stroke-width="1.3"/><circle cx="${x2 - 2}" cy="${y2}" fill="currentColor" r="2.8"/>`;
    };
    svg.innerHTML =
      $$(".upstream .map-node")
        .map((n) => wire(n, true))
        .join("") +
      $$(".downstream .map-node")
        .map((n) => wire(n, false))
        .join("");
  });
}
