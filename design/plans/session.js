// Tab-local grants. A bookmark contains navigation only. Explicit HTTP
// activity extends the idle timer, event traffic and polling do not.
const API = "/plans-api/v1/";
const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
let auth = null,
  catalogue = [],
  s = null,
  u = null,
  menu = false,
  dialogData = null,
  lastFocus = null;
let context = null,
  feed = null,
  lastBeat = 0,
  lastActive = 0,
  serial = 0,
  pairing = 0;
const drafts = new Map(),
  receipts = new Map(),
  pending = new Map();
const time = (ms) => (ms ? new Date(ms).toLocaleTimeString([], { hour12: false }) : "—");
const rel = (ms) => {
  if (!ms) return "No time";
  const d = Math.max(0, (Date.now() - ms) / 1000);
  return d < 10
    ? "just now"
    : d < 60
      ? Math.floor(d) + "s ago"
      : d < 3600
        ? Math.floor(d / 60) + "m ago"
        : d < 86400
          ? Math.floor(d / 3600) + "h ago"
          : new Date(ms).toLocaleDateString();
};
const route = () => location.pathname.match(/^\/plans\/(dir_[0-9a-f]{24})\/([0-9]+)$/);
const keyOf = (f, p) => f + "/" + p;
const draftKey = (r) =>
  keyOf(s.folder.id, s.id) + "/" + r.id + (r.phase === "question" ? "/" + r.target : "");
const canWrite = () => !!(s?.editable && s?.online && auth?.owner && !pending.has(keyOf(s.folder.id, s.id)));
async function request(path, data, signal, extra = {}) {
  const headers = { "X-Starflux-Plans": "1", ...extra };
  const options = {
    headers,
    cache: "no-store",
    credentials: "omit",
    redirect: "error",
    referrerPolicy: "no-referrer",
    signal: signal || AbortSignal.timeout(18000),
  };
  if (auth) headers["X-Plans-Session"] = auth.session;
  if (data !== undefined) {
    options.method = "POST";
    options.body = JSON.stringify(data);
    headers["Content-Type"] = "application/json";
    if (auth) headers["X-Plans-Csrf"] = auth.csrf;
  }
  const response = await fetch(API + path, options);
  if (!response.ok) {
    const reason = await response.json().catch(() => ({}));
    if (response.status === 401 && auth) lockTab();
    throw Object.assign(new Error(reason.error || "Plans service unavailable"), { status: response.status });
  }
  return signal ? response : response.json();
}
function lockTab() {
  auth = null;
  serial++;
  feed?.abort();
  context = null;
  catalogue = [];
  s = null;
  u = null;
  menu = false;
  document.title = "star/FLUX · Plans";
  drafts.clear();
  receipts.clear();
  pending.clear();
  modal.close();
  modal.replaceChildren();
  dialogData = null;
  note.hidden = true;
  landing(
    "Access expired",
    "Pair this tab again to continue.",
    btn("Pair browser", "pair", "", "btn primary", "shield"),
  );
}
function landing(title, copy, body) {
  app.innerHTML = `<main class="pair-screen"><section class="pair-box"><div class="pair-head">${brand}${swatch()}</div>
 <div class="pair-body"><h1>${esc(title)}</h1><p>${esc(copy)}</p>${body}</div></section></main>`;
}
async function copyPairCode() {
  const digits = $(".pair-code"),
    button = $('[data-op="copy-code"]'),
    status = $("#copy-status");
  if (!digits || !button || !status) return;
  try {
    await navigator.clipboard.writeText(digits.textContent);
    if (!digits.isConnected) return;
    button.innerHTML = icon("check") + "Copied";
    status.textContent = "Copied · Ctrl+V in Plans";
  } catch {
    if (!digits.isConnected) return;
    window.getSelection().selectAllChildren(digits);
    button.innerHTML = icon("copy") + "Copy code";
    status.textContent = "Code selected · Press Ctrl+C";
  }
}
async function pair() {
  const id = ++pairing,
    folder = route()?.[1] || "";
  try {
    const a = await request("pair/begin", { folder });
    if (id !== pairing) return;
    document.title = "star/FLUX · Pair " + a.code;
    landing(
      "Pair this browser",
      "Copy the code, then open Plans in star/FLUX for this folder.",
      `<div class="pair-transfer">
       <div class="pair-code">${esc(a.code)}</div>
       ${btn("Copy code", "copy-code", "", "btn primary", "copy")}
     </div>
     <div class="pair-line"><span id="copy-status" role="status">One tab · This computer</span><time id="ttl">${a.seconds} s</time></div>
     <p>Press <kbd>Ctrl+V</kbd> or choose <strong>Paste code</strong> in Plans. Check the digits and folder, then choose <strong>Allow</strong>.</p>
     <details class="block"><summary>Other ways to pair</summary>
       <p>Only one tab waiting? Press <kbd>K</kbd> in Plans to compare the code without copying it.</p>
       <p>Or run this command from the folder in a terminal.</p><code>starflux plans pair ${esc(a.code)}</code><p>Add <code>--read-only</code> for viewing or <code>--all</code> to include all registered folders.</p>
     </details>`,
    );
    const end = Date.now() + a.seconds * 1000;
    while (id === pairing) {
      await wait(950);
      if (id !== pairing) return;
      if ($("#ttl")) $("#ttl").textContent = Math.max(0, Math.ceil((end - Date.now()) / 1000)) + " s";
      const result = await request("pair/redeem", { ticket: a.ticket });
      if (result.pending) continue;
      auth = result;
      lastActive = Date.now();
      document.title = "star/FLUX · Plans";
      await chooseInitial();
      return;
    }
  } catch (e) {
    document.title = "star/FLUX · Plans";
    if (id === pairing)
      landing(
        auth ? "Could not open this plan" : "Pairing unavailable",
        e.message,
        btn("Try again", auth ? "choose" : "pair", "", "btn primary", "refresh"),
      );
  }
}
async function chooseInitial() {
  catalogue = (await request("folders")).folders;
  const path = route();
  const folder = catalogue.find((f) => f.id === path?.[1]) || catalogue[0];
  const plan =
    folder?.plans.find((p) => p.id === Number(path?.[2])) ||
    folder?.plans.find((p) => !p.archived) ||
    folder?.plans[0];
  if (!plan) {
    landing(
      "No plan selected",
      "Create or import a plan in STAR/FLUX, then refresh this list.",
      btn("Refresh", "choose", "", "btn primary", "refresh") +
        btn("Other folders", "switcher", "", "btn", "folder"),
    );
    return;
  }
  await selectPlan(folder.id, plan.id, true);
}
async function selectPlan(folder, plan, restore = false) {
  const current = ++serial;
  feed?.abort();
  context = null;
  closeDialog();
  s = null;
  menu = false;
  const wanted = restore ? location.hash : "";
  history.replaceState(null, "", "/plans/" + keyOf(folder, plan) + wanted);
  const next = {
    folder,
    plan,
    base: "folders/" + folder + "/plans/" + plan + "/",
    current,
    hash: "",
    lines: [],
    loading: false,
    queued: false,
  };
  context = next;
  landing("Opening plan", "Reading the saved report and task queue.", "");
  try {
    await refresh(next, true);
    if (context === next && auth) subscribe(next);
  } catch (err) {
    if (context === next && auth)
      landing(
        "Plan unavailable",
        err.message,
        btn("Retry", "choose", "", "btn primary", "refresh") + btn("Switch plan", "switcher"),
      );
  }
}
async function acceptedSource(ctx, snap) {
  const doc = snap.document;
  if (!doc) {
    ctx.hash = "";
    ctx.lines = [];
    return;
  }
  if (ctx.hash === doc.digest) return;
  const chunks = [];
  let at = 0;
  do {
    const page = await request(ctx.base + "source/" + doc.digest + "/" + at);
    if (context !== ctx) return;
    if (page.sha256 !== doc.digest || (page.next_offset != null && page.next_offset <= at))
      throw Error("The source revision changed");
    chunks.push(page.markdown);
    at = page.next_offset;
  } while (at != null);
  ctx.lines = chunks.join("").split("\n").slice(0, doc.lines);
  ctx.hash = doc.digest;
}
async function refresh(ctx = context, initial = false) {
  if (!ctx || ctx !== context || !auth) return;
  if (ctx.loading) {
    ctx.queued = true;
    return;
  }
  ctx.loading = true;
  try {
    const snap = await request(ctx.base + "snapshot");
    if (ctx !== context) return;
    await acceptedSource(ctx, snap);
    if (ctx !== context) return;
    const oldRevision = s?.revision;
    if (initial)
      u = {
        page:
          (snap.analysis.draft ?? snap.analysis.accepted)?.tasks?.length || snap.tasks.length
            ? "board"
            : "analysis",
        board: newBoard(),
        run: "",
        detail: "events",
        sub: "all",
        tab: "Summary",
        issue: 0,
        mark: new Set(),
        group: "All",
        filter: "All",
        q: "",
        task: "",
        inbox: "",
        logq: "",
        section: 0,
        line: 1,
        findSource: "",
        edition: "draft",
        coveragePage: 0,
      };
    if (!initial && snap.analysis.draft && !s.analysis.draft) {
      u.edition = "draft";
      u.coveragePage = 0;
    }
    if (oldRevision && oldRevision !== snap.revision) {
      u.mark.clear();
      u.board.selected.clear();
      if (u.board.quick === "selected") u.board.quick = "all";
      if (s.plan.hash !== snap.document?.digest) u.board = newBoard();
    }
    project(snap, ctx.lines);
    s.online = true;
    lastBeat = Date.now();
    if (initial) readRoute();
    if (!modal.open) attach();
    else if (dialogData?.revision) {
      const action = dialogData.action;
      const runId = action?.run || dialogData.key;
      const target = action?.target || dialogData.target;
      if (dialogData.revision !== s.revision || (target && run(runId)?.target !== target)) staleDialog();
    }
    if (initial) afterNavigation();
  } finally {
    ctx.loading = false;
    if (ctx.queued && ctx === context) {
      ctx.queued = false;
      refresh(ctx).catch(offline);
    }
  }
}
function offline() {
  if (!s) return;
  if (s.online) {
    s.online = false;
    attach();
  }
  if (modal.open) staleDialog();
}
async function subscribe(ctx) {
  const controller = new AbortController();
  feed = controller;
  let delay = 700;
  while (ctx === context && !controller.signal.aborted && auth) {
    try {
      const response = await request("folders/" + ctx.folder + "/events", undefined, controller.signal, {
        "X-Plans-Cursor": s.cursor,
      });
      const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
      let buffer = "";
      for (;;) {
        const { done, value } = await reader.read();
        if (ctx !== context || controller.signal.aborted) return;
        if (done) throw Error("Disconnected");
        buffer += value;
        let end;
        while ((end = buffer.indexOf("\n\n")) >= 0) {
          const frame = buffer.slice(0, end);
          buffer = buffer.slice(end + 2);
          const beat = JSON.parse(frame.slice(6));
          lastBeat = Date.now();
          delay = 700;
          if (
            !s.online ||
            s.cursor !== beat.cursor ||
            s.runs.some((r) => r.target && Date.now() - s.time > 30000)
          )
            await refresh(ctx);
          if (ctx !== context) return;
          reconcile();
        }
      }
    } catch (e) {
      if (ctx !== context || controller.signal.aborted || !auth) return;
      offline();
      await wait(delay);
      delay = Math.min(12000, delay * 2);
    }
  }
}
function reconnect() {
  feed?.abort();
  if (context && auth) subscribe(context);
}
function userActivity() {
  if (!auth || !s?.online || Date.now() - lastActive < 60000) return;
  lastActive = Date.now();
  request("active", {}).catch(offline);
}
setInterval(() => {
  if (s?.online && Date.now() - lastBeat > 26000) {
    offline();
    reconnect();
  }
  if (!s) return;
  for (const t of $$("[data-at]")) t.textContent = rel(Number(t.dataset.at));
  if ($(".clock")) $(".clock").textContent = time(Date.now());
}, 1500);
const task = (k) => s.by.get(k),
  run = (k) => s.runs.find((r) => r.id === k),
  alive = (r) => r.active && r.phase !== "ended";
const runs = () => s.runs.filter(alive),
  inboxRuns = () => runs().filter((r) => ["Needs input", "Review", "Approval"].includes(r.state));
const assigned = (t) => runs().find((r) => r.key === t.key),
  hold = (t) => !!t.hold,
  needs = (t) => t.needs.map(task).filter((p) => !p.done);
const status = (t) => t.status,
  effectiveRank = (t) => t.rank?.priority ?? t.priority;
const groupName = (m) => m.split(" · ").at(-1);
const groupCode = (t) =>
  t.external
    ? "↗"
    : t.milestone.match(/^[A-Za-z]\d+(?=\s|$)/)?.[0] || "M" + (s.groups.indexOf(t.milestone) + 1);
const groupTasks = (m) => s.tasks.filter((t) => t.milestone === m);
const token = (t) => (t.created ? "#" + String(t.num).padStart(3, "0") : t.key);
const tally = () =>
  s.tasks.reduce((a, t) => {
    a[t.status] = (a[t.status] || 0) + 1;
    return a;
  }, {});
const suggest = () => s.suggested.map((n) => s.numbers.get(n)).filter(Boolean);
const overlap = (t) => (t.conflicts?.length ? { title: "task #" + t.conflicts.join(", #") } : null);
const latest = (r) => r.events.at(-1);
const targetOf = (r) =>
  task(r.key) || {
    title: s.plan.title,
    project: "",
    key: "Plan " + s.id,
    acceptance: "Compare findings and proposals with the accepted source.",
  };
function runState(r, t) {
  if (!alive(r)) return "Ended";
  if (t?.done) return "Done";
  if (r.phase === "offline" && t?.rank.status !== "Review") return "Offline";
  if (r.phase === "approval") return "Approval";
  if (["question", "native_input"].includes(r.phase) || r.report?.[0] === "blocked") return "Needs input";
  if (r.report?.[0] === "review" || t?.stage === "review" || t?.rank.status === "Review") return "Review";
  if (r.phase === "native") {
    if (r.native && Date.now() - r.native.observed < 120000) {
      return (
        {
          working: "Working",
          needs_input: "Needs input",
          waiting_for_approval: "Approval",
          failed: "Failed",
          idle: "Idle",
          backend_unavailable: "Offline",
        }[r.native.state] || "Linked"
      );
    }
    return "Linked";
  }
  return { idle: "Idle", starting: "Starting", working: "Working" }[r.phase] || "Linked";
}
function project(snap, lines) {
  const draft = snap.analysis.draft,
    accepted = snap.analysis.accepted;
  if (!accepted) u.edition = "draft";
  if (!draft) u.edition = "accepted";
  const report = u.edition === "draft" ? draft : accepted;
  const current = !!report && report.document === snap.document?.digest;
  const approved = current && report === accepted,
    resolved = new Set(approved ? snap.analysis.resolved : []);
  const list = report?.tasks || [],
    saved = new Map(snap.tasks.map((t) => [t.link.key, t]));
  const tasks = list.map((t) => ({ ...t, proposal: true }));
  for (const t of snap.tasks)
    if (!list.some((a) => a.key === t.link.key))
      tasks.push({ key: t.link.key, line: t.link.line, milestone: t.milestone, title: t.title });
  const by = new Map(tasks.map((t) => [t.key, t])),
    numbers = new Map();
  for (const t of tasks) {
    const q = saved.get(t.key);
    if (q) {
      t.original = t.proposal ? { ...t } : null;
      const [body, ...criteria] = q.brief.split(" Acceptance criteria: ");
      Object.assign(t, {
        ...q,
        num: q.id,
        created: true,
        done: q.rank.status === "Done",
        status: q.rank.status,
        brief: body,
        acceptance: criteria.join(" Acceptance criteria: ") || "See the saved task brief.",
        line: q.link.line,
        stale: q.link.document !== snap.document?.digest,
      });
      numbers.set(q.id, t);
    } else {
      t.status = approved ? "Planned" : "Proposed";
      t.stale = !current;
    }
    t.after = [];
  }
  const separate = (key, title, status = "Unresolved") => ({
    key,
    title,
    status,
    done: status === "Done",
    needs: [],
    after: [],
    priority: 3,
    external: true,
    milestone: "Other tasks",
  });
  for (const x of snap.external) {
    const t = separate("@" + x.id, "#" + x.id + " · " + x.title, x.status);
    numbers.set(x.id, t);
    by.set(t.key, t);
  }
  for (const t of tasks) {
    if (t.created) t.needs = t.needs.map((n) => numbers.get(n)?.key || "@" + n);
    for (const k of t.needs) {
      if (!by.has(k)) by.set(k, separate(k, k + " · awaiting a proposal"));
      by.get(k).after.push(t.key);
    }
  }
  const plan = {
    ...report,
    title: snap.document?.title || snap.title,
    label: snap.document?.title || snap.title,
    folder: snap.folder.name,
    planId: snap.id,
    source: snap.document?.source,
    hash: snap.document?.digest,
    sections: snap.document?.sections || [],
    lines,
    gaps: report?.gaps || [],
    recommendations: report?.recommendations || [],
  };
  const events = snap.events.map((e) => ({ ...e, body: e.note, type: e.kind, at: e.time }));
  const all = snap.runs
    .map((raw, i) => {
      const t = numbers.get(raw.task),
        state = runState(raw, t);
      const records = events.filter((e) => e.run === raw.id);
      const proof = records
        .filter((e) => e.proof)
        .map((e) => [
          "Reported",
          e.proof.name,
          e.proof.revision,
          e.proof.procedure + "\n" + e.proof.detail,
          cap(e.proof.outcome),
        ]);
      const name = t?.title || (snap.analysis.analyzing ? "Plan analyst" : "Planning chat");
      return {
        ...raw,
        tint: i % 6,
        kind: t ? "task" : "analyst",
        name,
        key: t?.key,
        state,
        short: "C" + String(raw.pane).padStart(2, "0"),
        proof,
        events: records,
      };
    })
    .sort((a, b) => Number(alive(b)) - Number(alive(a)));
  const groups = uniq(tasks.map((t) => t.milestone));
  const refs = new Map();
  s = {
    ...snap,
    raw: snap,
    by,
    numbers,
    tasks,
    events,
    runs: all,
    analyst: all.find((a) => a.id === snap.author),
    plan,
    report,
    groups,
    approved,
    resolved,
    current,
    refs,
    online: true,
    clock: snap.time,
  };
  const reference = (line, apply) => {
    if (!line || !plan.sections.length) return;
    const i = sectionOf(line);
    if (!refs.has(i)) refs.set(i, { tasks: [], gaps: [] });
    apply(refs.get(i));
  };
  if (current) {
    list.forEach((t) => reference(t.line, (b) => b.tasks.push(by.get(t.key))));
    plan.gaps.forEach((g, j) => reference(g.line, (b) => b.gaps.push({ ...g, j })));
  }
  if (u.group !== "All" && !groups.includes(u.group)) u.group = "All";
  if (!task(u.task) || task(u.task).external) u.task = tasks[0]?.key || "";
  if (!plan.gaps[u.issue]) u.issue = 0;
  if (!plan.sections[u.section] || u.line > lines.length) {
    u.section = 0;
    u.line = 1;
  }
  if (u.coveragePage * 150 >= plan.sections.length) u.coveragePage = 0;
  if (!run(u.run)) u.run = all[0]?.id || "";
  if (!s.analyst && u.tab === "Analyst") u.tab = "Summary";
  buildTickets();
  document.title = "star/FLUX · " + plan.title + " · Plans";
}
