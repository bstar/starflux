// The view stores only navigation, filters and a temporary selection in this tab.
const boardEpics = () => groupTickets(s.tickets, (a) => a.epic);
function boardSidebar() {
  const epics = [...boardEpics()].map(([name, list]) => {
    const done = list.filter((a) => a.t.done).length;
    return `<button ${attr("board-epic", name)} class="group-link sb-epic ${u.board.path[0] === name ? "on" : ""}" title="${esc(name)} · ${done} of ${list.length} done">
    ${icon("epic", 15)}<span class="ellipsis">${esc(name)}</span><small>${done}/${list.length}</small></button>`;
  });
  return `<div class="side-groups">${label("Epics · " + epics.length)}<div class="side-scroll" id="group-nav">${epics.join("")}</div></div>`;
}
function boardSelect(key, name, values, empty) {
  const active = u.board[key];
  return `<label class="sb-select">${empty === undefined ? `<span>${esc(name)}</span>` : ""}<select id="board-${key}" data-board-filter="${key}" aria-label="${esc(name)}">
    ${empty === undefined ? "" : opt("", empty, active)}
    ${values.map((v) => (Array.isArray(v) ? opt(v[0], v[1], active) : opt(v, v, active))).join("")}</select></label>`;
}
function boardFilterBar() {
  const b = u.board;
  const count = [b.risk, b.kind, b.state, b.project].filter(Boolean).length;
  const sprint = [
    ["-", "Unscheduled"],
    ...uniq(s.tickets.map((a) => a.sprint).filter(Boolean)).map((v) => ["+" + v, v]),
  ];
  const controls = `${searchField("board-search", b.search, "Search tickets")}
    ${boardSelect("sprint", "Sprint", sprint, "All sprints")}
    ${b.layout === "cards" ? boardSelect("by", "Group by", Object.entries(boardGroups)) : btn(b.expanded.size ? "Collapse all" : "Expand all", "board-expand", "", "btn", "layers")}
    ${boardSelect("sort", "Sort", Object.entries(boardSorts))}
    <button class="btn sb-more" ${attr("board-filters")} aria-pressed="${b.filters}">${icon("settings")}Filters${count ? " · " + count : ""}</button>`;
  return `<div class="sb-controls">${controls}</div>
    ${
      b.filters
        ? `<div class="sb-controls sb-filters">
      ${boardSelect("state", "Workflow state", workflow, "All states")}
      ${boardSelect("kind", "Ticket type", ticketTypes, "All types")}
      ${boardSelect("risk", "Risk level", ticketRisks, "All risks")}
      ${boardSelect("project", "Project", uniq(s.tickets.map((a) => scope(a.t))).sort(), "All projects")}
      ${btn("Reset filters", "board-reset", "", "textbtn")}</div>`
        : ""
    }`;
}
function boardStats(list) {
  const link = (key, sym, name, short = name) => {
    const n = list.filter(boardQuick[key]).length;
    return `<button ${attr("board-quick", key)} class="sb-stat sb-${key}" aria-pressed="${u.board.quick === key}" title="${esc(name)}">${icon(sym, 15)}<b>${n}</b> ${esc(short)}</button>`;
  };
  return `<div class="sb-stats">${link("all", "ticket", "Tickets")}<span title="Total story points · ≈ includes suggested values" class="sb-pts">${pointLabel(list.filter(boardQuick[u.board.quick]))}</span>
   ${link("clear", "play", "No open blockers or assignments", "Clear")}
   ${link("blocked", "branch", "Waiting on dependencies, holds or agent blockers", "Blocked")}
   ${link("holds", "lock", "Owner holds", "Holds")}
   ${link("high", "risk", "High or critical risk", "High risk")}
   ${link("done", "check", "Done")}</div>`;
}
function boardScope() {
  const path = u.board.path;
  if (!path.length) return "";
  return `<div class="sb-scope">${btn("All epics", "board-path", "[]", "textbtn")}
    ${path.map((name, i) => `${icon("right", 13)}<button class="ellipsis" ${attr("board-path", JSON.stringify(path.slice(0, i + 1)))} title="${esc(name)}">${icon(treeLevels[i].toLowerCase(), 14)}${esc(name)}</button>`).join("")}
    ${ib("cross", "Clear hierarchy filter", "board-path", "[]")}</div>`;
}
function boardView() {
  const b = u.board,
    matches = boardMatches(b),
    list = orderedTickets(matches.filter(boardQuick[b.quick]));
  const hierarchy = b.layout === "hierarchy";
  const content = list.length ? (hierarchy ? hierarchyView(list) : cardView(list)) : "";
  const action = s.tickets.length
    ? btn(canWrite() ? "Plan sprint" : "Preview sprint", "board-sprint", "", "btn", "flag")
    : btn("Review analysis", "page", "analysis", "btn", "analysis");
  const nav = `<div class="seg" aria-label="Plan layout">${[
    ["cards", "board", "Board"],
    ["hierarchy", "layers", "Hierarchy"],
  ]
    .map(
      ([k, sym, v]) =>
        `<button ${attr("board-view", k)} aria-pressed="${b.layout === k}">${icon(sym, 15)}${v}</button>`,
    )
    .join("")}</div>`;
  const top = `<div class="sb-title"><div><h1>${hierarchy ? "Plan hierarchy" : "Sprint board"}</h1><p class="ellipsis" title="${esc(s.plan.title)}">${esc(s.plan.title)}</p></div><div class="tools">${nav}${action}${canWrite() && s.tasks.some((t) => t.created && !t.done) ? assignButton() : ""}</div></div>`;
  if (!s.tickets.length)
    return (
      top +
      blank("No tickets yet", "Open Analysis to review the plan and generate its first breakdown.", "board")
    );
  const selected = [...b.selected].map((k) => s.ticketByKey.get(k));
  const assignable = selected.every((a) => a.t.created && boardQuick.clear(a));
  const tools = selected.length
    ? `<div class="sb-selection">
    ${btn(count(selected.length, "selected", "selected") + " · " + pointLabel(selected), "board-quick", "selected", "textbtn", "check")}
    ${btn("Select visible", "board-visible", "", "textbtn", "", !list.some((a) => !a.t.stale && !b.selected.has(a.key)))}
    ${btn("Edit selected", "board-edit", "", "btn mini", "layers", !canWrite())}
    ${s.approved && selected.some((a) => !a.t.created) ? btn("Create tasks", "board-queue", "", "btn mini", "plus", !canWrite()) : ""}
    ${assignable ? btn("Assign selected", "board-assign", "", "btn mini", "agents", !s.slots || selected.length > 8 || !canWrite()) : ""}
    ${ib("cross", "Clear selection", "board-clear")}
    </div>`
    : "";
  const empty = `<div class="sb-no-results">${blank("No matching tickets", "Try a different search or clear the filters.", "search")}${btn("Clear filters", "board-reset")}</div>`;
  return `${top}${boardScope()}${boardStats(matches)}${boardFilterBar()}${tools}
    ${content || empty}`;
}
const sbType = (kind) =>
  `<span class="sb-type" data-kind="${esc(kind)}">${icon(shape(kind), 15)}${esc(kind)}</span>`;
const sbRisk = (a) =>
  `<span class="sb-risk" data-risk="${esc(a.risk)}" title="${a.saved.risk ? "Owner rated" : "Suggested"} · ${esc(a.risk)} risk">${icon("risk", 13)}${esc(a.risk)}</span>`;
const sbPoints = (a) =>
  `<span class="sb-points" title="${a.saved.points ? "Saved estimate" : "Suggested estimate"} in story points">${pointLabel([a])}</span>`;
const sbAssignee = (a) =>
  a.agents.length
    ? `<span class="sb-owner" title="${esc(a.agents.map((r) => r.provider + " · " + r.short + " · " + r.state).join(", "))}">${icon("agents", 14)}${a.agents.every((r) => !alive(r)) ? "Closed" : esc(a.agents.find(alive).short)}${a.agents.length > 1 ? " +" + (a.agents.length - 1) : ""}</span>`
    : `<span class="sb-owner">${a.t.done ? "Completed" : "Unassigned"}</span>`;
const sbMark = (a) =>
  canWrite() && !a.t.stale
    ? `<button class="sb-mark" ${attr("board-mark", a.key)} aria-pressed="${u.board.selected.has(a.key)}" title="Select ticket" aria-label="Select ${esc(a.t.title)}">${icon("check", 13)}</button>`
    : "";
function cardMeta(a) {
  const t = a.t;
  const dep = t.needs.length
    ? `<span title="${esc(a.open.map((p) => p.title).join(" · ") || "All prerequisites complete")}">${icon("branch", 14)}${a.open.length}/${t.needs.length} open</span>`
    : "";
  const flags = [];
  if (t.stale) flags.push(["history", "Earlier source", "Previous source revision"]);
  if (t.hold && !t.done) flags.push(["lock", "Hold", t.hold]);
  if (t.conflicts?.length && !t.done) flags.push(["warning", "Overlap", "Overlaps " + overlap(t).title]);
  if (a.blocked && !flags.length && !a.open.length) flags.push(["warning", "Blocked", "Agent blocker"]);
  if (boardQuick.clear(a)) flags.push(["play", "Clear", "No outstanding prerequisites or blockers"]);
  return `<div class="sb-card-meta">${flags.map(([sym, name, hint]) => `<span class="sb-flag" data-flag="${name}" title="${esc(hint)}">${icon(sym, 13)}${name}</span>`).join("")}
    ${dep}${t.after.length ? `<span title="Direct dependent tickets">${icon("arrow", 14)}${t.after.length} downstream</span>` : ""}
    ${a.sprint ? `<span class="ellipsis" title="Sprint · ${esc(a.sprint)}">${esc(a.sprint)}</span>` : ""}</div>`;
}
function ticketCard(a) {
  const t = a.t,
    b = u.board;
  const movable = canWrite() && !t.stale && b.by !== "workflow";
  const secondary =
    b.by === "kind" ? t.status : b.by === "workflow" && t.created ? a.kind : a.kind + " · " + t.status;
  return `<article class="sb-card" data-kind="${esc(a.kind)}" data-ticket="${esc(a.key)}" draggable="${movable}" data-selected="${b.selected.has(a.key)}">
    <div class="sb-id">${sbMark(a)}<span title="${esc(a.key)}" class="mono ellipsis">${esc(token(t))}</span>
    <span class="sb-card-state">${b.by === "kind" ? "" : icon(shape(a.kind), 13)}${esc(secondary)}</span>${priority(t)}</div>
    <button class="sb-open" ${attr("board-ticket", a.key)} title="${esc(t.title)}">${esc(t.title)}</button>
    <div class="sb-card-path" title="${esc(a.path.join(" › "))}">${icon("epic", 13)}<span class="ellipsis">${esc(a.epic)}</span></div>
    ${cardMeta(a)}
    <div class="sb-card-bottom">${sbRisk(a)}${sbPoints(a)}${sbAssignee(a)}</div>
  </article>`;
}
function cardView(list) {
  const b = u.board,
    lanes = boardLanes(list);
  let index = lanes.findIndex((l) => l.key === b.lane);
  if (index < 0)
    index = Math.max(
      0,
      lanes.findIndex((l) => l.tickets.length),
    );
  const many = lanes.length > 3;
  const jump = lanes
    .map(
      (l, i) =>
        `<button ${attr("board-lane", i)} aria-pressed="${index === i}">${esc(l.name)} <b>${l.tickets.length}</b></button>`,
    )
    .join("");
  const column = ({ key, name, tickets }, i) => {
    const sym =
      b.by === "kind"
        ? shape(key)
        : { workflow: "activity", sprint: "flag", risk: "risk", epic: "epic" }[b.by];
    return `<section class="sb-column" data-lane="${esc(key)}" data-current="${i === index}" aria-label="${esc(name)}">
      <div class="sb-cap">${icon(sym, 16)}<h2 class="ellipsis" title="${esc(name)}">${esc(name)}</h2><b>${tickets.length}</b><span>${pointLabel(tickets)}</span></div>
      <div class="sb-stack" tabindex="0" aria-label="${esc(name)} tickets">${tickets.map(ticketCard).join("") || `<p class="sb-none">No tickets</p>`}</div>
    </section>`;
  };
  return `<div class="sb-jump ${many ? "sb-many" : ""}" aria-label="Jump to a column">${jump}</div>
    <div class="sb-deck" data-scroll="${boardScrollKey()}" data-by="${b.by}">${lanes.map(column).join("")}</div>`;
}
function hierarchyView(list) {
  const b = u.board;
  if (!b.treeStarted) {
    b.treeStarted = true;
    for (let n = 1; n <= 3; n++) b.expanded.add(JSON.stringify(list[0].path.slice(0, n)));
  }
  function leaf(a) {
    return `<div class="sb-leaf" data-selected="${b.selected.has(a.key)}">${sbMark(a)}
    <button ${attr("board-ticket", a.key)}>${sbType(a.kind)}<span class="ellipsis" title="${esc(a.t.title)}">${esc(a.t.title)}</span>
    <span class="sb-leaf-info">${priority(a.t)}${sbRisk(a)}${sbPoints(a)}${badge(a.t.status, a.blocked ? "Blocked" : a.t.status)}</span></button></div>`;
  }
  function rows(tickets, depth) {
    if (depth === 3) return tickets.map(leaf).join("");
    const groups = groupTickets(tickets, (a) => a.path[depth]);
    return [...groups]
      .map(([name, items]) => {
        const path = JSON.stringify(items[0].path.slice(0, depth + 1));
        const open = b.expanded.has(path),
          type = treeLevels[depth];
        const done = items.filter((a) => a.t.done),
          waiting = items.filter((a) => a.blocked).length;
        const high = items.filter(highRisk).length;
        const next =
          depth === 2
            ? count(items.length, "ticket")
            : count(
                new Set(items.map((a) => a.path[depth + 1])).size,
                depth === 0 ? "feature" : "story",
                depth === 0 ? "features" : "stories",
              );
        return `<section class="sb-node" data-level="${type}">
        <div class="sb-branch">
        <button ${attr("board-fold", path)} aria-expanded="${open}">
          ${icon(open ? "down" : "right", 15)}
          <span class="sb-node-type">${icon(type.toLowerCase(), 15)}${type}</span>
          <span class="sb-node-name"><strong>${esc(name)}</strong><small>${next} · ${waiting} blocked · ${high} high risk</small></span>
          <span class="sb-rollup"><span>${pointLabel(items)}</span>
            <span>${done.length}/${items.length} done</span>
            <progress aria-label="Completed tickets" max="${items.length}" value="${done.length}"></progress>
          </span>
        </button>
        ${ib("board", "Open on board · " + name, "board-scope", path)}
        </div>${open ? rows(items, depth + 1) : ""}
      </section>`;
      })
      .join("");
  }
  const totals = treeLevels.map(
    (type, n) =>
      `<span>${icon(type.toLowerCase(), 15)}${count(new Set(list.map((a) => JSON.stringify(a.path.slice(0, n + 1)))).size, type.toLowerCase(), ["epics", "features", "stories"][n])}</span>`,
  );
  totals.push(`<span>${icon("ticket", 15)}${count(list.length, "ticket")}</span>`);
  return `<div class="sb-levels">${totals.join(icon("right", 14))}</div>
    <div class="sb-tree" data-scroll="${boardScrollKey()}" tabindex="0" aria-label="Ticket hierarchy">${rows(list, 0)}</div>`;
}
function boardScrollKey() {
  const b = u.board;
  return esc(
    JSON.stringify([
      s.folder.id,
      s.id,
      u.edition,
      b.layout,
      b.by,
      b.search,
      b.sort,
      b.sprint,
      b.kind,
      b.state,
      b.project,
      b.risk,
      b.quick,
      b.path,
    ]),
  );
}
function rememberBoardScroll() {
  const el = $(".sb-deck,.sb-tree");
  if (!el) return;
  return {
    key: el.dataset.scroll,
    top: el.scrollTop,
    left: el.scrollLeft,
    tabs: $(".sb-jump")?.scrollLeft,
    columns: new Map($$(".sb-stack").map((x) => [x.parentElement.dataset.lane, x.scrollTop])),
  };
}
function restoreBoardScroll(saved) {
  const el = $(".sb-deck,.sb-tree");
  if (!el || el.dataset.scroll !== saved.key) return;
  el.scrollTop = saved.top;
  el.scrollLeft = saved.left;
  if ($(".sb-jump")) $(".sb-jump").scrollLeft = saved.tabs;
  for (const stack of $$(".sb-stack"))
    stack.scrollTop = saved.columns.get(stack.parentElement.dataset.lane) || 0;
}
function boardAction(op, key) {
  const b = u.board;
  switch (op) {
    case "view":
      b.layout = key;
      return show("board");
    case "epic":
      menu = false;
      b.lane = null;
      b.path = b.path[0] === key ? [] : [key];
      break;
    case "path":
    case "scope":
      if (modal.open) closeDialog();
      b.lane = null;
      b.path = JSON.parse(key);
      if (op === "scope") {
        b.layout = "cards";
        return show("board");
      }
      break;
    case "filters":
      b.filters = !b.filters;
      break;
    case "reset":
      Object.assign(b, {
        path: [],
        search: "",
        quick: "all",
        kind: "",
        state: "",
        risk: "",
        project: "",
        sprint: "",
        lane: null,
      });
      break;
    case "quick":
      b.lane = null;
      b.quick = b.quick === key ? "all" : key;
      break;
    case "lane": {
      const column = $$(".sb-column")[+key];
      b.lane = column.dataset.lane;
      attach();
      const current = $('.sb-column[data-current="true"]');
      current.scrollIntoView({ inline: "start", block: "nearest" });
      $('.sb-jump [aria-pressed="true"]').scrollIntoView({ inline: "nearest", block: "nearest" });
      return;
    }
    case "fold":
      if (!b.expanded.delete(key)) b.expanded.add(key);
      break;
    case "expand":
      if (b.expanded.size) b.expanded.clear();
      else
        for (const a of boardMatches(b))
          for (let n = 1; n <= 3; n++) b.expanded.add(JSON.stringify(a.path.slice(0, n)));
      break;
    case "mark":
      if (!b.selected.delete(key)) b.selected.add(key);
      if (!b.selected.size && b.quick === "selected") b.quick = "all";
      break;
    case "visible":
      for (const a of boardMatches(b).filter(boardQuick[b.quick])) if (!a.t.stale) b.selected.add(a.key);
      break;
    case "clear":
      b.selected.clear();
      if (b.quick === "selected") b.quick = "all";
      break;
    case "assign":
      return launchDialog("", [...b.selected].map(task));
    case "sprint":
      return planSprint();
    case "review-sprint":
      return reviewSprint();
    case "queue":
      return preview({ type: "create_tasks", keys: [...b.selected].filter((k) => !task(k).created) });
    case "ticket":
      return ticketDrawer(s.ticketByKey.get(key));
    case "edit":
      return editTickets(key ? [key] : [...b.selected]);
    case "review":
      return reviewTicketChanges();
    case "deps":
      return editPrerequisites(task(key));
    case "review-deps":
      return preview({
        type: "set_prerequisites",
        task: task(dialogData.key).num,
        needs: $$("[data-dep] input:checked").map((el) => +el.value),
      });
  }
  attach();
}
// Direct manipulation uses the same owner review as a keyboard edit.
// Workflow states come exclusively from queue, hold and agent actions.
let draggedTicket;
document.addEventListener("dragstart", (e) => {
  const card = e.target.closest('.sb-card[draggable="true"]');
  if (!card || !canWrite()) return;
  draggedTicket = card.dataset.ticket;
  e.dataTransfer.effectAllowed = "move";
  e.dataTransfer.setData("text/plain", draggedTicket);
  card.classList.add("sb-dragging");
});
function clearDrop() {
  for (const el of $$(".sb-drop")) el.classList.remove("sb-drop");
}
document.addEventListener("dragover", (e) => {
  if (!draggedTicket) return;
  const column = e.target.closest(".sb-column");
  clearDrop();
  if (!column || column.contains($(".sb-dragging"))) return;
  e.preventDefault();
  column.classList.add("sb-drop");
});
document.addEventListener("drop", (e) => {
  if (!draggedTicket) return;
  const column = e.target.closest(".sb-column.sb-drop");
  if (!column) return;
  e.preventDefault();
  const field = u.board.by;
  if (["kind", "risk", "sprint", "epic"].includes(field))
    preview({ type: "plan_tickets", keys: [draggedTicket], patch: { [field]: column.dataset.lane } }).catch(
      errorMessage,
    );
});
document.addEventListener("dragend", () => {
  draggedTicket = null;
  clearDrop();
  $(".sb-dragging")?.classList.remove("sb-dragging");
});
