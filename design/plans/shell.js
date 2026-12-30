const titles = {
  board: "Board",
  overview: "Overview",
  agents: "Agents",
  tasks: "Tasks",
  map: "Dependencies",
  inbox: "Review inbox",
  analysis: "Analysis",
  plan: "Source plan",
  log: "Activity log",
};
const mainNav = ["board", "overview", "agents", "tasks", "map", "inbox"];
const visualName = "Kaleidoscope";
const selectedPalette = () => (document.documentElement.dataset.theme === "light" ? "Tahiti" : visualName);
const swatch = () => `<span class="color-keys" aria-hidden="true"><i></i><i></i><i></i></span>`;
function navigation() {
  const alerts = inboxRuns().length,
    p = s.plan;
  const navItem = (id, num = "") =>
    `<button ${attr("page", id)} class="nav-item nav-${id}" ${u.page === id ? 'aria-current="page"' : ""}>${icon(id === "log" ? "history" : id, 16)}<span>${titles[id]}</span>${num !== "" ? `<small ${id === "inbox" ? 'title="Agent requests"' : id === "analysis" ? 'title="Open gaps"' : ""} class="${id === "inbox" && num > 0 ? "attention" : ""}">${num}</small>` : ""}${u.page === id && num === "" ? icon("right", 13) : ""}</button>`;
  return `<div class="side-head"><button ${attr("page", "overview")} class="brand-home" aria-label="star/FLUX overview">${brand}</button>${ib("cross", "Close navigation", "sidebar", "", "iconbtn mobile")}</div>
 <button class="workspace" ${attr("switcher")} aria-label="Change workspace · ${esc(p.folder)}" title="Change workspace">${icon("folder", 16)}<strong class="ellipsis">${esc(p.folder)}</strong>${icon("swap", 16)}</button>
 <nav aria-label="Workspace">${label("Workspace")}${mainNav.map((k) => navItem(k, { agents: runs().length, tasks: s.tasks.length, inbox: alerts }[k])).join("")}${navItem("log")}</nav>
 <nav aria-label="Plan">${label("Plan review")}${navItem("analysis", p.gaps.length - s.resolved.size)}${navItem("plan")}</nav>
 ${
   onBoard()
     ? boardSidebar()
     : `<div class="side-groups">${label("Milestones")}<div class="side-scroll" id="group-nav">${s.groups
         .map((m, i) => {
           const list = groupTasks(m),
             done = list.filter((t) => t.done).length,
             active = list.filter((t) => assigned(t)).length;
           return `<button ${attr("milestone", i)} class="group-link ${u.page === "tasks" && u.group === m ? "on" : ""}" title="${esc(m)} · ${done} of ${list.length} done"><span class="gnum ${active ? "current" : done === list.length ? "completed" : ""}">${esc(groupCode(list[0]))}</span><span class="ellipsis">${esc(s.plan.shortMilestones?.[i] || groupName(m))}</span><small>${done}/${list.length}</small></button>`;
         })
         .join("")}</div></div>`
 }
 <div class="side-end">${btn("Switch plan", "switcher", "", "nav-item", "swap")}${btn("Connection", "options", "", "nav-item", "signal")}</div>`;
}
function header() {
  const uncertain = pending.get(keyOf(s.folder.id, s.id));
  return `<div class="bar"><div class="crumbs">${ib("menu", "Show navigation", "sidebar", "", "iconbtn hamburger")}${btn(s.plan.folder, "switcher", "", "textbtn folder-name")}<span class="slash">/</span>${btn("Plan " + s.id, "page", "analysis", "textbtn crumb-plan")}<span class="slash">/</span><strong>${titles[u.page]}</strong></div>
 <div class="bar-actions"><div class="mode" aria-label="Report">${s.analysis.draft && s.analysis.accepted ? ["draft", "accepted"].map((k) => `<button ${attr("edition", k)} aria-pressed="${u.edition === k}">${k === "draft" ? "Proposed" : "Approved"}</button>`).join("") : `<button ${attr("page", "analysis")}>${esc(s.status)}</button>`}</div>
 ${btn("Find", "search", "", "command", "search").replace("</button>", `<kbd>/</kbd></button>`)}
 ${ib("theme", "Switch between Kaleidoscope and Tahiti", "theme")}${ib("settings", "Connection and receipts", "options")}</div></div>
 ${s.online ? "" : `<div class="offline">${icon("warning")}<span>Disconnected · last update ${time(s.time)}. Drafts stay in this tab.</span>${btn("Reconnect", "connect", "", "btn mini")}</div>`}
 ${uncertain ? `<div class="offline">${icon("warning")}<span>Awaiting confirmation from STAR/FLUX.</span>${btn("Check receipt", "receipt", uncertain, "btn mini", "", !s.online)}</div>` : ""}`;
}
function statusLine() {
  return `<footer class="bottom"><button class="theme-readout" ${attr("theme")} title="Switch appearance">${swatch()}<span>${selectedPalette()}</span></button><i></i>
 <span class="foot-region">${esc(s.plan.folder)} <span>/</span> Library ${s.library_revision} <span>/</span> Queue ${s.queue_revision}</span>
 <span class="edge"></span>${btn(s.online ? "Local · " + (s.editable ? "Owner" : "Read only") : "Offline", "options", "", "server", s.online ? "signal" : "warning")}</footer>`;
}
function banner(title, desc, actions = "") {
  return `<div class="page-head"><div><h1>${esc(title)}</h1><p>${esc(desc)}</p></div>${actions ? `<div class="tools">${actions}</div>` : ""}</div>`;
}
function groupTabs(values, on, op) {
  return `<div class="seg">${values.map(([k, v]) => `<button ${attr(op, k)} aria-pressed="${String(on) === String(k)}">${esc(v)}</button>`).join("")}</div>`;
}
function attach() {
  if (!s || !u) return;
  const boardScroll = onBoard() && rememberBoardScroll();
  const head = $(".side-scroll"),
    list = $(".task-list"),
    rail = $(".right-rail"),
    area = $("main");
  const thread = $(".thread"),
    before = {
      threadId: thread?.dataset.run,
      threadTop: thread?.scrollTop,
      follow: !thread || thread.scrollHeight - thread.scrollTop - thread.clientHeight < 25,
      head: head?.scrollTop || 0,
      list: list?.scrollTop || 0,
      rail: rail?.scrollTop || 0,
      area: area?.scrollTop || 0,
      same: area?.dataset.page === u.page,
    };
  const n = document.activeElement;
  const active =
    n?.id && app.contains(n)
      ? { id: n.id, start: n.selectionStart, end: n.selectionEnd, scroll: n.scrollTop }
      : null;
  const openDetails = $$(".proof").map((d) => d.open),
    proofScroll = $(".proof-wrap")?.scrollTop || 0;
  const nodes = [".inspect-content", ".doc-text", ".run-list", ".log-rows"];
  const scroll = nodes.map((n) => $(n)?.scrollTop || 0);
  const focused = n?.dataset?.op ? [n.dataset.op, n.dataset.key] : null;
  const routes = {
    board: boardView,
    overview: overview,
    agents: agents,
    tasks: tasksView,
    map: mapView,
    inbox: inbox,
    analysis: analysis,
    plan: source,
    log: activity,
  };
  const content = routes[u.page]();
  app.innerHTML = `<div class="layout ${menu ? "mobile-nav" : ""}"><div class="shade" ${attr("sidebar")}></div><aside id="side">${navigation()}</aside><div class="canvas">${header()}<main tabindex="-1" data-page="${u.page}">${content}</main>${statusLine()}</div></div>`;
  if ($(".side-scroll")) $(".side-scroll").scrollTop = before.head;
  if (before.same) {
    $("main").scrollTop = before.area;
    if ($(".task-list")) $(".task-list").scrollTop = before.list;
    if ($(".right-rail")) $(".right-rail").scrollTop = before.rail;
  }
  if ($(".thread"))
    $(".thread").scrollTop =
      before.same && before.threadId === $(".thread").dataset.run && !before.follow
        ? before.threadTop
        : $(".thread").scrollHeight;
  if (before.same) {
    if (active && !modal.open) {
      const field = document.getElementById(active.id);
      if (field) {
        field.focus({ preventScroll: true });
        if (active.start != null) field.setSelectionRange(active.start, active.end);
        field.scrollTop = active.scroll;
      }
    }
    if (before.threadId === $(".thread")?.dataset.run) {
      $$(".proof").forEach((d, i) => {
        if (openDetails[i] != null) d.open = openDetails[i];
      });
      if ($(".proof-wrap")) $(".proof-wrap").scrollTop = proofScroll;
    }
    nodes.forEach((name, i) => {
      if ($(name)) $(name).scrollTop = scroll[i];
    });
  }
  if (boardScroll) restoreBoardScroll(boardScroll);
  if (u.page === "map") queueMap();
  if (focused && !modal.open) {
    const [x, y] = focused;
    $$("button[data-op]")
      .find((b) => b.dataset.op === x && b.dataset.key === y)
      ?.focus({ preventScroll: true });
  }
}
function show(page, changes = {}) {
  menu = false;
  Object.assign(u, { page }, changes);
  attach();
  remember();
  afterNavigation();
}
function afterNavigation() {
  $("main").scrollTop = 0;
  if (u.page === "plan") revealLine();
  if (u.page === "tasks") showCurrentTask();
}
function openTask(k) {
  show("tasks", { task: k, filter: "All", group: "All", q: "", inspect: true });
}
function openRun(id, detail = "events", page = "agents") {
  show(page, { run: id, detail, sub: "all", inbox: id });
  focusDetail();
}
function focusDetail() {
  const a = $(".run-panel") || $(".inspector");
  if (a && window.innerWidth < 801) a.scrollIntoView({ block: "start" });
}
function jumpSource(l) {
  let section = s.plan.sections.findLastIndex(([i]) => i <= l);
  show("plan", { line: l, section: Math.max(0, section), findSource: "" });
}
function assignButton() {
  return btn(
    "Assign work",
    "assign",
    "",
    "btn primary",
    "plus",
    !canWrite() || !s.tasks.some((t) => t.created && !t.done) || !s.slots,
  );
}
function phases() {
  if (!s.tasks.length) return "";
  const by = tally(),
    n = s.tasks.length,
    done = by.Done || 0,
    order = ["Done", "Active", "Review", "Ready", "Blocked", "Planned", "Proposed"].filter((x) => by[x]);
  const groups = s.groups
    .map((m, i) => {
      const arr = groupTasks(m),
        n = arr.length,
        completed = arr.filter((t) => t.done).length;
      return `<div class="phase" style="--weight:${Math.max(n, 4)}">
   <button class="phase-name" ${attr("milestone", i)} title="${esc(m)} · ${completed}/${n}"><span>${esc(groupCode(arr[0]))}</span><span class="phase-n" aria-hidden="true">${completed === n ? icon("check", 13) : ""}</span></button>
   <div class="segments">${arr.map((t) => `<button class="${tone(status(t))}" data-state="${status(t)}" ${attr("task", t.key)} tabindex="-1" title="${esc(token(t) + " · " + t.title + " · " + status(t))}" aria-label="${esc(t.title + " · " + status(t))}"></button>`).join("")}</div></div>`;
    })
    .join("");
  return `<section class="progress-box" aria-label="Task progress"><div class="progress-head">
 <div class="progress-title"><strong>${Math.round((100 * done) / n)}%</strong><span>${done} of ${n} tasks done</span></div>
 <div class="legend">${order.map((k) => `<button class="legend-entry ${tone(k)}" ${attr("filter", k)}><i></i>${k} <b>${by[k]}</b></button>`).join("")}</div></div>
 <div class="phase-strip">${groups}</div></section>`;
}
function remember() {
  const selected =
    {
      board: [u.board.layout],
      overview: [u.run, u.detail],
      agents: [u.run, u.detail],
      tasks: [u.task],
      map: [u.task],
      analysis: [u.tab, u.issue],
      plan: [u.line],
      inbox: [u.inbox],
    }[u.page] || [];
  const route = [u.page, ...selected].map(encodeURIComponent).join("/");
  if (location.hash !== "#" + route) history.pushState(null, "", "#" + route);
}
function readRoute() {
  let parts;
  try {
    parts = location.hash.slice(1).split("/").map(decodeURIComponent);
  } catch {
    return;
  }
  const [page, k, other] = parts;
  if (!Object.hasOwn(titles, page)) return;
  u.page = page;
  if (page === "board") u.board.layout = k === "hierarchy" ? k : "cards";
  if (["overview", "agents"].includes(page) && run(k)) {
    u.run = k;
    u.detail = other === "proof" ? "proof" : "events";
    u.sub = "all";
  }
  if (["tasks", "map"].includes(page) && task(k) && !task(k).external) {
    u.task = k;
    u.group = u.filter = "All";
    u.q = "";
  }
  if (page === "plan" && +k >= 1 && +k <= s.plan.lines.length) {
    u.line = +k;
    u.section = sectionOf(+k);
    u.findSource = "";
  }
  if (
    page === "analysis" &&
    ["Summary", "Milestones", "Gaps", "Recommendations", "Coverage", "Analyst", "Changes"].includes(k)
  ) {
    u.tab = k;
    if (s.plan.gaps[+other]) u.issue = +other;
  }
  if (page === "inbox" && k) u.inbox = k;
}
addEventListener("popstate", () => {
  if (!s || !auth) return;
  const path = route();
  if (path && keyOf(path[1], path[2]) !== keyOf(s.folder.id, s.id)) {
    selectPlan(path[1], +path[2], true);
    return;
  }
  closeDialog();
  readRoute();
  attach();
  afterNavigation();
});
