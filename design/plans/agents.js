const eventIcons = {
  start: "play",
  read: "book",
  change: "branch",
  check: "proof",
  report: "activity",
  review: "eye",
  question: "question",
  owner: "talk",
  queued: "clock",
  delivered: "check",
  closed: "check",
  withdrawn: "cross",
  stopped: "cross",
};
function liveClock() {
  return `<div class="playback"><span class="playtime"><i class="dot ${s.online ? "pulse" : ""}"></i><span class="clock">${time(Date.now())}</span></span>${ib("refresh", "Refresh this plan", "refresh")}</div>`;
}
function agentRow(r) {
  const t = targetOf(r),
    e = latest(r);
  return `<button ${attr("run", r.id)} class="agent-row ${r.id === u.run ? "chosen" : ""} tint${r.tint % 6}" aria-pressed="${r.id === u.run}">
 <span class="run-index">${esc(r.short)}</span>
 <span class="agent-name"><strong>${esc(r.name)}</strong><span class="subline"><span class="provider">${esc(r.provider)}</span> <span>/</span> ${esc(scope(t))} <span class="mono">${esc(token(t))}</span></span></span>
 <span class="agent-state">${badge(r.state)}</span>
 <span class="agent-last ellipsis">${esc(r.question || r.report?.[1] || e?.title || "No recent events")}</span><span class="ctime" data-at="${e?.at || r.updated || 0}">${e?.at || r.updated ? rel(e?.at || r.updated) : "—"}</span></button>`;
}
function historyPlot(agents) {
  agents = agents.filter((r) => r.events.length);
  if (!agents.length) return "";
  const mins =
    5 *
    Math.max(4, Math.min(12, Math.ceil((s.clock - Math.min(...agents.map((r) => r.events[0].at))) / 300000)));
  const span = mins * 60000,
    start = s.clock - span;
  const line = (r) => {
    const anchors = r.events.filter((e) => e.at >= start),
      left = Math.max(0, (100 * (r.events[0].at - start)) / span),
      right = Math.max(0, (100 * (latest(r).at - start)) / span);
    return `<div class="histline tint${r.tint % 6}"><button ${attr("run", r.id)} title="${esc(r.name)}" class="run-index">${esc(r.short)}</button><div class="hist-track">
   <span class="hist-bar" style="left:${left}%;width:${Math.max(0, right - left)}%"></span>
   ${anchors.map((e) => `<button class="hist-pin ${["question", "review"].includes(e.type) ? "special" : ""}" style="left:${(100 * (e.at - start)) / span}%" ${attr("trace", e.id)} aria-label="${esc(r.name + " · " + time(e.at) + " · " + e.title)}" title="${esc(time(e.at) + " · " + e.title)}"></button>`).join("")}</div></div>`;
  };
  const times = Array.from(
    { length: 5 },
    (_, i) => `<time>${i === 4 ? "Now" : time(start + (span * i) / 4).slice(0, 5)}</time>`,
  ).join("");
  return `<section class="panel history-plot"><div class="panel-head"><h2>${icon("activity")}Run history</h2><span class="edge"></span>${btn("Activity log", "page", "log", "textbtn", "history")}</div><div class="histchart">${agents.map(line).join("")}<div class="hist-axis">${times}</div></div></section>`;
}
function upcomingDecisions() {
  const held = s.tasks.filter(hold).slice(0, 5);
  if (!held.length) return "";
  return `<section class="panel upcoming"><div class="panel-head"><h2>${icon("lock")}Owner decisions</h2><span class="edge"></span>${btn("All holds", "filter", "On hold", "textbtn", "right")}</div>
 ${held.map((t) => `<button class="attention-row" ${attr("task", t.key)}><span class="mono">${esc(groupCode(t))}</span><span><strong>${esc(t.title)}</strong><span class="secondary">${esc(t.hold)}</span></span>${icon("right", 14)}</button>`).join("")}</section>`;
}
function nextAssignments() {
  const ready = suggest();
  if (!ready.length) return "";
  return `<section class="panel next-assignments"><div class="panel-head"><h2>${icon("branch")}Ready to assign</h2><span class="edge"></span>${btn("Review batch", "assign", "", "textbtn", "right", !canWrite())}</div>
 <div class="parallel">${ready.map((t) => `<button ${attr("task", t.key)}><span class="mono">${esc(token(t))}</span><span><strong>${esc(t.title)}</strong><span class="secondary">${esc(scope(t))} <em>/</em> ${esc(groupName(t.milestone))}</span></span>${priority(t)}${icon("right", 13)}</button>`).join("")}</div></section>`;
}
function attentionRow(r) {
  const e = latest(r);
  const ask = r.state !== "Review";
  return `<button ${attr("attention", r.id)} class="attention-row"><span class="tile ${tone(r.state)}">${icon(ask ? "talk" : "proof", 17)}</span><span><strong>${esc(ask ? r.question || r.report?.[1] || e?.title || r.state : targetOf(r).title)}</strong><span class="secondary">${esc(r.name)} · ${ask ? r.state : count(r.proof.length, "record") + " attached"}</span></span><span class="attend ${tone(r.state)}">${ask ? "Open" : "Review"} ${icon("right", 14)}</span></button>`;
}
function roster(whole = false) {
  const arr = whole
    ? s.runs.filter((r) => (u.sub === "past" ? !alive(r) : u.sub === "active" ? alive(r) : true))
    : runs();
  const heading = whole
    ? groupTabs(
        [
          ["all", "All runs"],
          ["active", "Open"],
          ["past", "Closed"],
        ],
        u.sub,
        "runfilter",
      )
    : `<h2>${icon("agents", 18)}Agents <span class="counter">${runs().length}</span></h2><span class="edge"></span>${btn("View all", "page", "agents", "textbtn")}`;
  return `<section class="panel roster"><div class="panel-head">${heading}</div><div class="run-list">${arr.map((r) => agentRow(r)).join("") || blank(s.approved ? "No runs here" : "Waiting for approval", s.approved ? "Open Tasks to create approved work, then assign a ready task." : "Review the analysis before creating tasks.", "agents")}</div></section>`;
}
function attentionPanel() {
  const arr = inboxRuns();
  return `<section class="panel needs-you"><div class="panel-head"><h2>${icon("inbox", 18)}Waiting for you <span class="counter ${arr.length ? "attention" : ""}">${arr.length}</span></h2><span class="edge"></span>${btn("Open inbox", "page", "inbox", "textbtn")}</div>
 ${arr.map(attentionRow).join("") || blank("No agent requests", "Questions and result reviews will appear here.", "check")}</section>`;
}
const eventNames = {
  decision: "Owner",
  delivery: "Delivery",
  turn: "Turn",
  approval: "Approval",
  analysis: "Analysis",
  command: "Command",
  tool: "Tool",
  message: "Agent",
  end: "Closed",
  error: "Error",
  start: "Start",
  read: "Read",
  change: "Edit",
  check: "Test",
  report: "Update",
  review: "Review",
  question: "Question",
  owner: "You",
  queued: "Queued",
  delivered: "Receipt",
  closed: "Accepted",
  withdrawn: "Withdrawn",
  stopped: "Stopped",
};
function timeline(r) {
  if (!r.events.length)
    return `<div class="thread" data-run="${esc(r.id)}"><div class="pad">${box(r.report?.[1] || "No earlier activity was recorded for this chat. Future public updates will appear here.", "soft", "history")}</div></div>`;

  return `<div class="thread" data-run="${r.id}" id="thread" tabindex="0" aria-label="Observable events from this run">${r.events
    .map((e, i) => {
      const co =
        {
          start: "muted",
          read: "blue",
          change: "violet",
          report: "mint",
          question: "orange",
          review: "violet",
          owner: "pink",
          queued: "orange",
          check: "done",
          closed: "done",
          withdrawn: "red",
        }[e.type] || "muted";
      return `<article data-event="${esc(e.id)}" class="event ${co} ${i + 1 === r.events.length ? "latest" : ""}"><time>${time(e.at)}</time><div class="event-body"><div class="event-h"><span class="event-type">${esc(eventNames[e.type] || "Event")}</span><strong>${esc(e.title)}</strong></div><p>${esc(e.body)}</p></div></article>`;
    })
    .join("")}</div>`;
}
function proofRows(r, all = false) {
  return r.proof
    .map(
      ([type, title, sub, body, state], i) =>
        `<details class="proof" ${all || !i ? "open" : ""}><summary>${icon(type === "Patch" ? "branch" : "proof", 15)}<span class="proof-title"><strong>${esc(title)}</strong><small>${esc(type)} · ${esc(sub)}</small></span>${badge(state)}${icon("down", 15)}</summary><pre>${esc(body)}</pre></details>`,
    )
    .join("");
}
function evidence(r, all = false) {
  const t = targetOf(r);
  const changes = r.events.filter((e) => ["change", "revision"].includes(e.kind));
  return `<div class="proof-wrap ${all ? "whole" : ""}" tabindex="0"><div class="criteria">${label("Acceptance criteria")}<p>${esc(t.acceptance)}</p></div>
 ${changes.length ? `<div class="criteria">${label("Reported changes")}${changes.map((e) => `<p><time>${time(e.at)}</time> ${esc(e.note)}</p>`).join("")}</div>` : ""}
 ${r.review_issue && r.state === "Review" ? box(r.review_issue, "warn", "warning") : ""}
 ${proofRows(r, all) || blank("No records yet", "This run has no attached verification results.", "proof")}
 ${box("The assigned agent supplied these records. Check the procedure and revision before accepting the result.", "soft", "info")}</div>`;
}
function runPanel(r) {
  if (!r)
    return `<section class="panel run-panel no-run">${blank("Select a run", "See what the agent did, inspect its evidence and send a prompt.", "activity")}</section>`;
  const t = targetOf(r);
  return `<section class="panel run-panel"><div class="run-head tint${r.tint % 6}"><span class="run-index">${esc(r.short)}</span><div class="min0"><h2>${esc(r.name)}</h2><div class="secondary"><span>${esc(r.provider)}</span> / ${esc(scope(t))}</div></div><span class="edge"></span>${badge(r.state)}
 ${r.target ? ib("settings", "Manage run", "manage", r.id) : ""}</div>
 <button class="task-jump" ${r.kind === "analyst" ? attr("line", 1) : attr("task", t.key)}><span class="mono">${esc(token(t))}</span><span>${esc(t.title)}</span>${icon("right", 15)}</button>
 ${r.kind !== "analyst" ? `<div class="run-brief"><p>${esc(t.brief)}</p><div class="tools">${btn("Source L" + t.line, "line", t.line, "textbtn", "plan", t.stale)}${btn(groupCode(t) + " · " + groupName(t.milestone), "maptask", t.key, "textbtn", "map")}</div></div>` : ""}
 <div class="tabline">${[
   ["events", "Timeline", r.events.length],
   ["proof", "Evidence", r.proof.length],
 ]
   .map(
     ([key, name, n]) =>
       `<button ${attr("detail", key)} aria-pressed="${u.detail === key}">${name}<span class="mini-count">${n}</span></button>`,
   )
   .join(
     "",
   )}<span class="edge"></span>${r.kind === "analyst" ? ib("plan", "Read source", "line", 1) : ib("map", "See dependencies", "maptask", t.key)}</div>
 ${u.detail === "proof" ? evidence(r) : timeline(r)}${u.detail === "events" && r.kind !== "analyst" ? `<div class="run-criteria"><div class="panel-head"><h2>${icon("proof")}Acceptance tests</h2></div><p>${esc(t.acceptance)}</p>${r.proof.length ? `<div class="inline-evidence">${proofRows(r, true)}</div>` : ""}</div>` : ""}${composer(r)}</section>`;
}
function unassigned() {
  if (!s.report) return noRuns();
  const action = s.approved
    ? btn("Choose tasks", "page", "tasks", "btn", "tasks")
    : btn("Review analysis", "page", "analysis", "btn primary", "analysis");
  return `<div class="unassigned"><div class="stack"><div class="panel-head"><h2>${icon("layers")}Milestones</h2><span class="edge"></span>${btn("Dependencies", "page", "map", "textbtn", "map")}</div>${milestones()}</div>
 <div class="stack"><section class="panel reading"><h2>${icon("agents")}${s.approved ? "Ready for assignment" : "Analysis awaiting review"}</h2>
 <p>${s.approved ? "Choose a task to inspect its prerequisites, then review the agent’s instructions." : "Review the proposed breakdown and holds before creating tasks. No agents are assigned."}</p>
 <div class="tools">${action}</div>${firstRisk()}</section>${nextAssignments()}${upcomingDecisions()}</div></div>`;
}
function noRuns() {
  const has = s.tasks.some((t) => t.created);
  return `<section class="panel landing"><span class="tile mint">${icon(s.approved ? "tasks" : "analysis", 24)}</span><h2>${!s.approved ? "Review the plan first" : has ? "Choose a ready task" : "Create the first task"}</h2><p>${!s.approved ? "Open the analysis to inspect milestones, decisions and proposed tasks." : has ? "You can preview a conflict-free assignment before starting an agent." : "Choose the tasks you want in your queue. You can review the required prerequisites before confirming."}</p>${!s.approved ? btn("Review analysis", "page", "analysis", "btn primary", "analysis") : has ? assignButton() : btn("Browse tasks", "page", "tasks", "btn primary", "tasks")}</section>`;
}
function overview() {
  const live = runs();
  if (live.length && !live.some((r) => r.id === u.run)) {
    u.run = live[0].id;
    u.detail = "events";
  }
  return `${banner(s.plan.label, `${count(s.groups.length, "milestone")}  /  ${count(s.tasks.filter(hold).length, "hold")}`, liveClock() + assignButton())}
 ${phases()}${live.length ? `<div class="columns overview"><div class="stack">${roster()}${attentionPanel()}${historyPlot(live)}${nextAssignments()}${upcomingDecisions()}</div>${runPanel(run(u.run))}</div>` : unassigned()}`;
}
function agents() {
  const list = s.runs.filter((r) => (u.sub === "past" ? !alive(r) : u.sub === "active" ? alive(r) : true));
  if (!list.some((r) => r.id === u.run)) {
    u.run = list[0]?.id || "";
    u.detail = "events";
  }
  return `${banner("Agents", `${count(runs().filter((r) => r.state === "Working").length, "working agent")}  /  ${inboxRuns().length} need attention  /  ${s.runs.length - runs().length} closed`, liveClock() + assignButton())}
 ${s.runs.length ? `<div class="columns agents">${roster(true)}${runPanel(run(u.run))}</div>` : noRuns()}`;
}
function inbox() {
  const asks = inboxRuns(),
    held = s.tasks.filter((t) => hold(t));
  const all = [...asks.map((r) => r.id), ...held.map((t) => t.key)];
  if (!all.includes(u.inbox)) {
    u.inbox = all[0] || "";
    u.detail = run(u.inbox)?.state === "Review" ? "proof" : "events";
  }
  const r = run(u.inbox),
    t = task(u.inbox);
  if (r) u.run = r.id;
  return `${banner("Review inbox", `${count(asks.filter((a) => a.state === "Needs input").length, "question")}  /  ${count(asks.filter((a) => a.state === "Review").length, "result")}  /  ${count(held.length, "owner hold")}`, liveClock())}
 <div class="columns inbox"><div class="stack"><section class="panel"><div class="panel-head"><h2>Agent requests</h2></div>${asks.map(attentionRow).join("") || blank("No pending requests", "Questions and results will appear here.", "check")}</section>
 <section class="panel"><div class="panel-head"><h2>Owner holds <span class="counter">${held.length}</span></h2></div>${held.map((t) => `<button class="attention-row ${u.inbox === t.key ? "chosen" : ""}" ${attr("held", t.key)}><span class="tile orange">${icon("lock")}</span><span><strong>${esc(t.title)}</strong><span class="secondary">${esc(t.hold)}</span></span>${icon("right")}</button>`).join("") || blank("No holds", "All owner decisions have been recorded.", "check")}</section></div>
 ${t ? inspector(t) : runPanel(r)}</div>`;
}
function composer(r) {
  const t = task(r.key);
  const draft = drafts.get(draftKey(r)) || "";
  const state = r.phase === "question" ? "Reply" : r.phase === "working" ? "Next turn" : "New turn";
  const info = (msg) => `<div class="pad">${box(msg, "soft", "lock")}</div>`;
  if (!alive(r)) return info("This assignment has ended. The saved activity is read-only.");
  if (t?.done) return info("Task accepted. The conversation stays open in STAR/FLUX.");
  if (!s.editable) return info("This view is read-only.");
  if (!r.target && r.state !== "Review")
    return info(`Open chat ${r.pane} in STAR/FLUX. This conversation has no verified browser connection.`);
  if (r.queued)
    return `<div class="pad"><div class="queue-banner"><b>${icon("clock")}Waiting for the provider</b><div class="tools">${btn("Withdraw", "withdraw", r.id, "btn mini", "", !canWrite())}${btn("Check receipt", "receipt", r.queued, "btn mini", "history", !s.online)}</div></div></div>`;
  if (r.phase === "approval" || r.phase === "native_input")
    return info(`Request waiting in STAR/FLUX chat ${r.pane}. Respond in that terminal.`);
  if (r.state === "Review")
    return `<div class="review-actions"><p>${icon("shield", 16)} Owner review required</p><div class="tools">${r.target ? btn("Request changes", "changes", r.id, "btn", "talk", !canWrite() || r.phase !== "idle") : `<span class="secondary">Request changes in chat ${r.pane}</span>`}${btn("Review result", "review", r.id, "btn primary", "proof", !canWrite())}</div></div>`;
  return `<div class="compose-wrap">${r.question ? box(r.question, "soft", "question") : ""}<div class="composer"><span class="prompt-mark" aria-hidden="true">❯</span>
 <textarea id="message" data-run="${esc(r.id)}" rows="2" maxlength="6000" placeholder="${r.phase === "question" ? "Reply to" : "Message"} ${esc(r.name)}…" aria-label="Message to ${esc(r.name)}">${esc(draft)}</textarea>
 <div class="composer-footer"><span class="target">${icon(r.phase === "question" ? "talk" : "clock", 14)}${s.online ? state : "Draft only"}<i>·</i>${esc(r.short)}</span><span class="edge"></span>${btn("Review prompt", "prepare", r.id, "btn primary mini", "send", !canWrite() || !draft.trim() || r.phase === "starting")}</div></div></div>`;
}
function activity() {
  const list = s.events
    .slice()
    .reverse()
    .filter(
      (e) =>
        !u.logq ||
        [e.note, e.title, run(e.run)?.name, run(e.run)?.provider, e.kind]
          .join(" ")
          .toLowerCase()
          .includes(u.logq.toLowerCase()),
    );
  return `${banner("Activity log", count(s.events.length, "record") + "  /  Newest first", liveClock())}<section class="panel log"><div class="panel-head">${searchField("log-filter", u.logq, "Filter by agent, event or text")}</div>
 <div class="log-rows">${
   list
     .map((e) => {
       const r = run(e.run),
         t = s.numbers.get(e.task);
       return `<button class="logrow" ${attr(r ? "trace" : t ? "task" : "page", r ? e.id : t?.key || "analysis")}><time title="${esc(new Date(e.time).toLocaleString())}">${time(e.time)}</time>${icon(eventIcons[e.type] || "activity")}<span>${esc(r?.provider || (e.type === "decision" ? "Owner" : "STAR/FLUX"))}<small>${esc(r?.short || t?.key || "Plan " + s.id)}</small></span><div><b>${esc(e.title)}</b><p>${esc(e.note)}</p></div>${icon("right")}</button>`;
     })
     .join("") ||
   blank("No matching activity", "New public progress, checks and decisions will appear here.", "activity")
 }</div></section>`;
}
function trace(id) {
  const e = s.events.find((x) => x.id === id);
  if (!e || !run(e.run)) return;
  openRun(e.run, "events", u.page === "overview" && alive(run(e.run)) ? "overview" : "agents");
  const node = $$("[data-event]").find((n) => n.dataset.event === id);
  if (node) {
    node.scrollIntoView({ block: "center" });
    node.classList.add("noted");
  }
}
