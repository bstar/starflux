// Ticket inspection reuses the same IDs, assignment prompts and review flows as Tasks.
function relatedTickets(keys) {
  return (
    keys
      .map((k) => {
        const t = task(k);
        return `<button class="sb-related" ${attr(t.external ? "external" : "board-ticket", k)}>
      ${icon(t.external ? "open" : t.done ? "check" : "ticket", 15)}
      <span>${esc(t.title)}</span>${badge(t.status)}</button>`;
      })
      .join("") || `<p class="sb-muted">None</p>`
  );
}
function ticketActions(a) {
  const t = a.t;
  const actions = [];
  if (canWrite() && !t.stale) actions.push(btn("Edit ticket", "board-edit", a.key, "btn primary", "layers"));
  if (!t.created) {
    if (!s.approved) actions.push(btn("Review analysis", "page", "analysis", "btn", "analysis"));
    else if (canWrite()) actions.push(btn("Create task", "create", a.key, "btn", "plus"));
  } else if (canWrite() && !t.done) {
    if (!a.blocked && ["Ready", "Active", "Review"].includes(t.status))
      actions.push(
        btn(a.agents.length ? "Add agent" : "Assign agent", "assign", a.key, "btn", "agents", !s.slots),
      );
    actions.push(
      t.hold
        ? btn("Release hold", "release", a.key, "btn", "lock")
        : btn("Place hold", "sethold", a.key, "btn", "lock"),
    );
  }
  actions.push(btn("Map", "maptask", a.key, "btn", "map"));
  if (t.line && !t.stale) actions.push(btn("L" + t.line, "line", t.line, "btn", "plan"));
  actions.push(btn("Tasks", "task", a.key, "btn", "tasks"));
  return `<div class="tools">${actions.join("")}</div>`;
}
function ticketGuidance(a) {
  const t = a.t;
  const lines = [];
  if (!t.done && a.agents.length && !a.agents.some(alive))
    lines.push("The linked chat closed. Open its history below or add another agent.");
  if (t.stale) lines.push("This ticket references an earlier source revision.");
  if (t.hold && !t.done) lines.push("Owner hold · " + t.hold);
  if (t.conflicts?.length && !t.done) lines.push("Overlapping assignment · " + overlap(t).title);
  for (const agent of a.agents)
    if (agent.report?.[0] === "blocked") lines.push(agent.short + " · " + agent.report[1]);
  if (a.open.length) lines.push("Waiting on " + count(a.open.length, "prerequisite") + ".");
  if (!t.created)
    lines.push(
      (s.approved ? "Create a queue task" : "Approve the analysis and create a queue task") +
        " before assigning work or changing dependencies.",
    );
  if (!lines.length && boardQuick.clear(a)) lines.push("Ready for assignment.");
  if (!lines.length) return "";
  return box(lines.join(" "), a.blocked || t.stale ? "warn" : "soft", a.blocked ? "lock" : "info");
}
function ticketDrawer(a) {
  if (!a) throw Error("This ticket is no longer available.");
  const t = a.t;
  const path = a.path
    .map(
      (name, i) => `<button ${attr("board-scope", JSON.stringify(a.path.slice(0, i + 1)))}>
    <span>${icon(treeLevels[i].toLowerCase(), 14)}${treeLevels[i]}</span><strong>${esc(name)}</strong>${icon("right", 14)}</button>`,
    )
    .join("");
  const agents = s.runs
    .filter((r) => r.key === a.key)
    .map(
      (r) =>
        `<button class="sb-related" ${attr("openrun", r.id)}>${icon("agents")}<span>${esc(r.provider)} · ${esc(r.short)}</span>${badge(r.state)}</button>`,
    )
    .join("");
  const gaps = a.mapped
    .map(
      (g) =>
        `<button class="sb-related" ${attr("showgap", g.n)}>${icon("warning", 15)}<span>${esc(g.finding)}</span>${badge(cap(g.severity))}</button>`,
    )
    .join("");
  const canLink = canWrite() && t.created && t.stage === "open" && !a.agents.length;
  const why = a.suggested;
  const info = `<div class="sb-facts">${sbType(a.kind)}${badge(t.status)}${priority(t)}${effectiveRank(t) < t.priority ? pill("Effective P" + effectiveRank(t)) : ""}${sbRisk(a)}${sbPoints(a)}</div>
    <h2>${esc(t.title)}</h2>
    <p class="sb-muted">${esc(scope(t))} · ${esc(a.sprint || "Unscheduled")} · ${esc(token(t))}</p>
    ${ticketActions(a)}${ticketGuidance(a)}
    <div class="sb-paths">${path}</div>
    <div class="sb-rationale">
    <p><b>${a.saved.points ? "Owner estimate" : "Suggested estimate"} · ${a.points} pt</b> ${a.saved.points ? "" : esc(why.sizing.join(", ") || "single area with no prerequisites")}</p>
    <p><b>${a.saved.risk ? "Owner rating" : "Suggested risk"} · ${esc(a.risk)}</b> ${esc(why.reasons.join(", ") || (!a.saved.risk ? "no elevated risk signals" : ""))}</p>
    <p class="sb-muted">≈ marks a suggested estimate. Unsaved types and parents come from the title, milestone and source headings or acceptance criteria.</p></div>
    <div class="sb-section"><h3>Agents</h3>${agents || '<p class="sb-muted">Unassigned</p>'}</div>
    <div class="sb-section"><div class="spread"><h3>Prerequisites · ${t.needs.length - a.open.length}/${t.needs.length} done</h3>
    ${canLink ? btn("Edit links", "board-deps", a.key, "btn mini", "branch") : ""}</div>${relatedTickets(t.needs)}</div>
    <div class="sb-section"><h3>Dependents · ${t.after.length} direct · ${via(t, "after").size} total</h3>${relatedTickets(t.after)}</div>
    <div class="sb-section"><h3>Brief</h3><p class="preserve">${esc(t.brief)}</p>
    <h3>Acceptance tests</h3><p class="preserve">${esc(t.acceptance)}</p></div>
    ${gaps ? `<div class="sb-section"><h3>Open findings on this line</h3>${gaps}</div>` : ""}`;
  dialog("Ticket · " + t.key, info, "", { ticket: a.key }, "sb-drawer");
  $(".dialog-body").scrollTop = 0;
}
function editTickets(keys) {
  ready();
  const bulk = keys.length > 1;
  const a = s.ticketByKey.get(keys[0]);
  const current = bulk ? {} : a.saved;
  const textField = (field, name, max) => {
    const suggestions = uniq(
      s.tickets.map((item) => item[field]).filter((value) => value && value.length <= max),
    );
    return `<label class="field">${name}
      <input data-edit="${field}" id="edit-${field}" maxlength="${max}" list="choices-${field}" autocomplete="off" value="${esc(current[field])}" placeholder="${esc(bulk ? "Leave unchanged" : a.suggested[field] || "Unscheduled")}">
      </label><datalist id="choices-${field}">${suggestions.map((v) => `<option value="${esc(v)}"></option>`).join("")}</datalist>`;
  };
  const choice = (field, name, options) => {
    const active = current[field] ?? "";
    const fallback = bulk
      ? "Leave unchanged"
      : "Auto · " + a.suggested[field] + (field === "points" ? " pt" : "");
    return `<label class="field">${name}<select data-edit="${field}" id="edit-${field}">${opt("", fallback, active)}
      ${options.map((v) => opt(v, field === "points" ? v + " pt" : v, active)).join("")}</select></label>`;
  };
  const inputs = `<div class="sb-edit">
   <p>${bulk ? "Only changed fields apply to the selection." : esc(a.t.title)}</p>
   <div class="sb-edit-row">${choice("kind", "Type", ticketTypes)}${choice("points", "Story points", estimates)}${choice("risk", "Risk", ticketRisks)}</div>
   ${textField("sprint", "Sprint", 60)}
   ${bulk ? '<label class="sb-reset"><input type="checkbox" id="clear-sprint"> Return to unscheduled backlog</label>' : ""}
   ${textField("epic", "Epic", 120)}${textField("feature", "Feature", 120)}${textField("story", "Story", 160)}
   <p class="sb-muted">${bulk ? "Open one ticket to restore its suggested values." : "Clear a parent field or select Auto to restore the suggestion. Clear Sprint to return this ticket to the unscheduled backlog."} Planning edits leave approval, assignments and queue state unchanged.</p>
  </div>`;
  dialog(
    bulk ? "Edit " + keys.length + " tickets" : "Edit ticket · " + a.key,
    inputs,
    actionButton("Review changes", "board-review"),
    { keys, current },
    "wide",
  );
}
function reviewTicketChanges() {
  ready();
  const { keys, current } = dialogData;
  const patch = {};
  for (const el of $$("[data-edit]")) {
    const field = el.dataset.edit,
      value = el.value.trim();
    if (String(current[field] ?? "") !== value) patch[field] = field === "points" ? Number(value) : value;
  }
  if ($("#clear-sprint")?.checked) patch.sprint = "";
  if (!Object.keys(patch).length) throw Error("Change at least one field to continue.");
  return preview({ type: "plan_tickets", keys, patch });
}
function editPrerequisites(t) {
  ready();
  const blocked = via(t, "after");
  const rows = s.tasks
    .filter((p) => p.created && p !== t)
    .map((p) => {
      const cycle = blocked.has(p.key);
      return `<label data-dep="${esc(p.key)}"><input type="checkbox" value="${p.num}" ${t.needs.includes(p.key) ? "checked" : ""} ${cycle ? "disabled" : ""}>
      <span><strong>${esc(token(p) + " · " + p.title)}</strong><small>${cycle ? "Depends on this ticket" : esc(p.status)}</small></span></label>`;
    })
    .join("");
  dialog(
    "Edit dependencies",
    `<p>${esc(t.title)}</p>
    <p>Choose the queue tasks that must finish first. External dependencies stay linked. Downstream tickets would form a cycle and are unavailable.</p>
    ${searchField("dep-search", "", "Find a prerequisite")}
    <div class="pick sb-deps">${rows || "<p>No other tasks in this plan.</p>"}</div>`,
    actionButton("Review links", "board-review-deps"),
    { key: t.key },
    "wide",
  );
}

// A capacity check is useful even on a read-only grant. A preview only
// proposes moves for checked tickets and keeps existing sprint members.
function planSprint() {
  const b = u.board;
  const target = b.sprint.startsWith("+") ? b.sprint.slice(1) : "";
  const checked = b.selected.size ? [...b.selected].map((k) => s.ticketByKey.get(k)) : [];
  const list = orderedTickets(
    uniq([...checked, ...boardMatches(b).filter(boardQuick[b.quick])]).filter((a) => !a.t.stale && !a.t.done),
  );
  const choices = uniq(s.tickets.map((a) => a.sprint).filter(Boolean));
  const rows = list
    .map(
      (
        a,
      ) => `<label><input type="checkbox" data-sprint-key="${esc(a.key)}" ${b.selected.has(a.key) ? "checked" : ""}>
    <span><strong>${esc(a.t.title)}</strong>
    <small>${esc(a.kind)} · P${effectiveRank(a.t)} · ${esc(a.sprint || "Unscheduled")}${a.t.hold ? " · Hold" : ""}${a.open.length ? " · " + count(a.open.length, "dependency", "dependencies") : ""}</small></span>
    ${sbRisk(a)}${sbPoints(a)}</label>`,
    )
    .join("");
  dialog(
    canWrite() ? "Plan sprint" : "Preview sprint",
    `<div class="sb-sprint-fields">
    <label class="field">Sprint<input id="sprint-name" list="known-sprints" value="${esc(target)}" maxlength="60" autocomplete="off" placeholder="New or existing sprint"></label>
    <datalist id="known-sprints">${choices.map((v) => `<option value="${esc(v)}"></option>`).join("")}</datalist>
    <label class="field">Capacity in points<input type="number" id="sprint-capacity" min="1" max="99999" step="1" placeholder="Optional"></label>
    </div>
    <p>Check tickets to add or move. Existing members stay in the sprint. Capacity is for this comparison only. ≈ includes suggested points.</p>
    <div class="sb-sprint-total" aria-live="polite"></div>
    <div class="sb-sprint-list">${rows || "<p>No open tickets match this view.</p>"}</div>
    <p>${canWrite() ? "Saving a sprint leaves approval, blockers and agent assignments unchanged." : "Read-only preview. Pair with owner access to save a sprint."}</p>`,
    canWrite() ? actionButton("Review sprint", "board-review-sprint", "", true) : "",
    { sprint: true },
    "wide",
  );
  updateSprint();
}
function sprintSelection() {
  const target = $("#sprint-name").value.trim();
  const selected = $$("[data-sprint-key]:checked")
    .map((el) => s.ticketByKey.get(el.dataset.sprintKey))
    .filter(Boolean);
  const existing = target ? s.tickets.filter((a) => a.sprint === target) : [];
  return {
    target,
    items: uniq([...existing, ...selected]),
    moves: selected.filter((a) => a.sprint !== target),
  };
}
function updateSprint() {
  const { target, items, moves } = sprintSelection();
  const capacity = $("#sprint-capacity").valueAsNumber;
  const left = capacity - pointSum(items);
  const remaining =
    capacity > 0 ? (left < 0 ? " · " + -left + " pt over capacity" : " · " + left + " pt left") : "";
  const inside = new Set(items.map((a) => a.key));
  const missing = uniq(
    items.filter((a) => !a.t.done).flatMap((a) => a.open.filter((t) => !inside.has(t.key))),
  );
  const summary = $(".sb-sprint-total");
  summary.innerHTML = `<strong>${count(items.length, "ticket")} · ${pointLabel(items)}<span class="${left < 0 ? "sb-over" : ""}">${esc(remaining)}</span></strong>
    <small>${items.filter((a) => a.blocked).length} blocked · ${items.filter(boardQuick.holds).length} holds · ${items.filter(highRisk).length} high risk</small>
    ${missing.length ? `<small>${count(missing.length, "open prerequisite")} outside the sprint · ${esc(missing.slice(0, 4).map(token).join(", "))}${missing.length > 4 ? " …" : ""}</small>` : ""}`;
  const next = $('[data-op="board-review-sprint"]');
  if (next) next.disabled = !target || !moves.length || !canWrite() || dialogData.revision !== s.revision;
}
function reviewSprint() {
  ready();
  const { target, moves } = sprintSelection();
  if (!target || !moves.length) throw Error("Choose a sprint name and tickets to move.");
  return preview({ type: "plan_tickets", keys: moves.map((a) => a.key), patch: { sprint: target } });
}
