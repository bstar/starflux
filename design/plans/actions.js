function dialog(title, body, footer = "", data = {}, cls = "") {
  if (!modal.open) lastFocus = document.activeElement;
  dialogData = { revision: s?.revision, ctx: context, ...data };
  modal.className = cls;
  modal.innerHTML = `<div class="dialog-head"><h2 id="dlg-title">${esc(title)}</h2>${ib("cross", "Close dialog", "dismiss")}</div>
 <div class="dialog-body">${body}<div class="dialog-error" role="alert"></div></div>${footer ? `<div class="dialog-footer"><small>${icon("shield", 14)}${esc(s?.folder.name)} · Plan ${s?.id}</small><span class="edge"></span>${btn("Cancel", "dismiss")}${footer}</div>` : ""}`;
  if (!modal.open) modal.showModal();
  (modal.querySelector("[autofocus]") || modal.querySelector(".dialog-head button"))?.focus();
}
function closeDialog() {
  const shown = modal.open;
  if (shown) modal.close();
  modal.replaceChildren();
  dialogData = null;
  if (shown && s) attach();
  if (lastFocus?.isConnected) lastFocus.focus({ preventScroll: true });
}
function staleDialog() {
  if (!modal.open || !$(".dialog-footer")) return;
  for (const b of $$(".dialog-footer button")) if (b.dataset.op !== "dismiss") b.disabled = true;
  $(".dialog-error").textContent = "The connection or revision changed. Close this dialog and review again.";
}
function errorMessage(e) {
  if (e.name === "AbortError") return;
  if (modal.open && $(".dialog-error")) $(".dialog-error").textContent = e.message;
  else toast(e.message);
}
function ready() {
  if (!canWrite()) throw Error("A current owner connection is required.");
  if (modal.open && (dialogData.ctx !== context || dialogData.revision !== s.revision))
    throw Error("The revision changed. Review this action again.");
}
function actionButton(label, op, key = "", disabled = false) {
  return btn(label, op, key, "btn primary", "arrow", disabled);
}
let preparing = false;
async function preview(action) {
  ready();
  if (preparing) return;
  preparing = true;
  const ctx = context,
    rev = s.revision,
    from = dialogData;
  const req = { folder: s.folder.id, plan: s.id, expected: rev, action };
  try {
    const result = await request("intents/preview", req);
    if (ctx !== context || rev !== s.revision || dialogData !== from) {
      toast("The view changed. Review this action again.");
      return;
    }
    const d = result.display;
    const commit = {
      confirmation_id: result.confirmation_id,
      display_digest: result.display_digest,
      operation_id: crypto.randomUUID(),
    };
    const label =
      {
        assign: "Start work",
        analyze: "Start analysis",
        message: action.revise ? "Request changes" : "Send prompt",
        withdraw: "Withdraw",
        stop: "Stop chat",
        create_tasks: "Create tasks",
        plan_tickets: "Save planning",
        set_hold: "Place hold",
        set_prerequisites: "Save dependencies",
        approve_analysis: "Approve analysis",
        discard_analysis: "Discard analysis",
        accept_result: "Mark done",
        accept_document: "Accept document",
      }[action.type] || "Confirm decision";
    const confirmCheck =
      action.type === "accept_result"
        ? `<label class="confirm-check"><input type="checkbox" id="evidence-ok">I reviewed each check against the acceptance criteria and current revision.</label>`
        : "";
    dialog(
      d.title,
      `<div class="context-box">${icon("shield")}<div><b>${esc(s.plan.title)}</b><span>Library ${s.library_revision} · Queue ${s.queue_revision} · Expires in two minutes</span></div></div>
     <p class="preserve">${esc(d.detail)}</p>${d.items.map((i) => `<div class="assignment"><strong>${esc(i.label)}</strong><p class="preserve">${esc(i.body)}</p></div>`).join("")}${confirmCheck}`,
      actionButton(label, "commit", "", !!confirmCheck),
      { commit, action, expires: Date.now() + result.seconds * 1000 },
      "wide",
    );
  } finally {
    preparing = false;
  }
}
function rememberReceipt(record) {
  const ref = receipts.get(record.operation_id) || {};
  const terminal = !["unknown", "queued", "claimed"].includes(record.status);
  receipts.set(record.operation_id, { ...ref, ...record, terminal });
  const key = keyOf(record.folder, record.plan);
  if (pending.get(key) === record.operation_id && record.status !== "unknown") pending.delete(key);
  if (record.status === "acknowledged" && ref.draftId && drafts.get(ref.draftId) === ref.text)
    drafts.delete(ref.draftId);
  const next = receipts.get(record.operation_id);
  if (terminal) {
    delete next.text;
    delete next.draftId;
  }
  if (record.status === "unknown") pending.set(key, record.operation_id);
  while (receipts.size > 100) {
    const closed = [...receipts.values()].find((r) => r.terminal);
    if (!closed) break;
    receipts.delete(closed.operation_id);
  }
}
async function checkReceipt(id, allowMissing = true) {
  const ctx = context;
  let rec;
  try {
    rec = await request("operations/" + id);
  } catch (e) {
    if (!allowMissing || e.status !== 404 || ctx !== context || !receipts.has(id)) throw e;
    rec = {
      ...receipts.get(id),
      status: "unknown",
      summary: "No receipt found. Check your plan or chat before taking further action.",
    };
  }
  if (ctx !== context) return;
  rememberReceipt(rec);
  {
    dialog(
      "Operation receipt",
      `<p>${badge("Review", rec.status)} ${esc(rec.summary)}</p><code>${esc(id)}</code>${(rec.rows || []).map((row) => `<p>Chat ${row.pane} · ${esc(row.provider)} · ${esc(row.status)}</p>`).join("")}${rec.status === "unknown" ? box("Inspect the native plan and conversation before taking further action. STAR/FLUX will not replay this request.", "warn", "warning") + btn("I checked the plan · resume controls", "inspected", id, "btn", "check") : ""}`,
    );
  }
  if (ctx && ctx.folder === rec.folder && ctx.plan === rec.plan) await refresh(ctx);
}
let checking = false;
async function reconcile() {
  if (checking || !auth?.owner || !s) return;
  checking = true;
  try {
    for (const [id, r] of receipts) {
      if (r.terminal || r.folder !== s?.folder.id || r.plan !== s?.id || r.sending) continue;
      const latest = await request("operations/" + id);
      if (latest.status !== r.status) {
        rememberReceipt(latest);
        toast(latest.summary);
        await refresh();
      }
    }
  } catch (e) {
    if (!e.status) offline();
  } finally {
    checking = false;
  }
}
async function commit() {
  ready();
  const { ctx, action, commit: body, expires } = dialogData;
  if (!body || Date.now() >= expires) throw Error("Confirmation expired. Review again.");
  if (action.type === "accept_result" && !$("#evidence-ok")?.checked) return;
  const id = body.operation_id,
    key = keyOf(s.folder.id, s.id);
  const r = run(action.run);
  const initial = {
    folder: s.folder.id,
    plan: s.id,
    operation_id: id,
    status: "unknown",
    sending: true,
    summary: "Awaiting receipt",
    draftId: r ? draftKey(r) : null,
    text: action.text,
  };
  pending.set(key, id);
  receipts.set(id, initial);
  closeDialog();
  try {
    const rec = await request("operations", body);
    initial.sending = false;
    rememberReceipt(rec);
    if (ctx !== context) return;
    u.mark.clear();
    if (action.type === "approve_analysis") u.edition = "accepted";
    await refresh(ctx);
    if (ctx !== context) return;
    if (rec.status === "applied") {
      if (action.type === "create_tasks") {
        if (onBoard()) {
          u.board.by = "workflow";
          u.board.layout = "cards";
          show("board");
        } else openTask(action.keys[0]);
      }
      if (action.type === "assign" && rec.rows?.length) openRun(rec.rows[0].run);
      if (action.type === "analyze") show("analysis", { tab: "Analyst", detail: "events" });
      if (action.type === "approve_analysis") show("analysis", { tab: "Summary" });
    }
    if (rec.status === "partial" || rec.status === "unknown") await checkReceipt(id);
    else toast(rec.summary);
  } catch (e) {
    initial.sending = false;
    if (e.status && [400, 401, 403, 409, 422].includes(e.status)) {
      try {
        await checkReceipt(id, false);
        return;
      } catch (err) {
        if (err.status !== 404) throw err;
      }
      pending.delete(key);
      receipts.delete(id);
      if (ctx === context) {
        await refresh(ctx);
        toast(e.message);
      }
    } else {
      if (ctx === context) offline();
      toast("Outcome unconfirmed. Check the receipt before retrying.");
    }
  }
}
async function switcher() {
  const data = await request("folders");
  catalogue = data.folders;
  const links = catalogue
    .map(
      (f) =>
        `<div class="block">${label([f.collection, f.name].filter(Boolean).join(" / "))}<div class="switch-list">${f.plans.map((p) => `<button ${attr("switch", keyOf(f.id, p.id))}><span>${icon("book")}</span><span><strong>${esc(p.title)}</strong><small>Plan ${p.id} ${p.archived ? "· Archived" : p.review ? "· Awaiting review" : ""}</small></span>${icon(s?.id === p.id && s?.folder.id === f.id ? "check" : "right")}</button>`).join("") || box(f.error || "This folder has no saved plans.")}</div></div>`,
    )
    .join("");
  dialog(
    "Switch plan",
    links +
      box(
        "Only paired folders appear here. Pair a new tab with --all to include other folders.",
        "soft",
        "lock",
      ),
  );
}
async function settings() {
  const ctx = context;
  const recent = new Map();
  if (s.online && auth.owner) {
    const data = await request(ctx.base + "receipts");
    if (ctx !== context) return;
    for (const r of data.receipts) recent.set(r.operation_id, r);
  }
  for (const r of receipts.values()) {
    if (r.folder === s.folder.id && r.plan === s.id && !recent.has(r.operation_id))
      recent.set(r.operation_id, r);
  }
  const rows = [...recent.values()].sort((a, b) => (b.time || Date.now()) - (a.time || Date.now()));
  dialog(
    "Local connection",
    `<div class="assignment"><strong>${esc(s.plan.folder)} · Plan ${s.id}</strong><p>${esc(location.origin)} · ${auth.owner ? "Owner" : "Read only"}</p>
 <p>Last update ${time(lastBeat)} · Library ${s.library_revision} · Queue ${s.queue_revision}</p></div>
 <p>Closing this tab leaves the service and agents running. Reloading requires pairing again. Unsent drafts stay in this tab.</p>
 <div class="tools">${btn("Reconnect", "connect", "", "btn", "signal")}${btn("Switch plan", "switcher", "", "btn", "swap")}</div>
 <div class="block">${label("Recent actions · this plan")}${rows.map((r) => `<button class="receipt-row" ${attr("receipt", r.operation_id)}>${esc(r.title || r.summary)} <small>${r.time ? esc(rel(r.time)) + " · " : ""}${esc(r.status)}</small></button>`).join("") || "<p>No recent actions available.</p>"}</div>
 <p>Use <code>starflux plans revoke</code> to disconnect all paired tabs. <code>starflux plans stop</code> closes the local listener.</p>`,
  );
}
function launchDialog(key, tickets) {
  ready();
  const selected = tickets ?? (key === "selected" ? [...u.mark].map(task) : key ? [task(key)] : suggest());
  const extra = selected.length === 1 && ["Active", "Review"].includes(selected[0]?.status);
  const choices = s.raw.tasks
    .map((q) => s.numbers.get(q.id))
    .filter((t) => t.status === "Ready" || selected.includes(t));
  if (!choices.length) {
    dialog(
      "Assign work",
      blank("No tasks ready", "Check decisions and prerequisites before assigning work.", "lock"),
    );
    return;
  }
  const chosen = new Set(selected.map((t) => t.key));
  dialog(
    "Assign work",
    `<div class="spread"><strong>${s.slots} free terminal slots</strong><small>Maximum 8 per batch</small></div>
 <p>${extra ? "Choose a distinct role for this additional agent." : "Suggested work avoids conflicts across this folder. Review each selection."}</p>
 <div class="pick">${choices
   .map((t) => {
     const blocked = t.conflicts.length || (!extra && t.status !== "Ready") || (extra && !chosen.has(t.key));
     return `<label><input type="checkbox" data-assign="${esc(t.key)}" ${chosen.has(t.key) ? "checked" : ""} ${blocked ? "disabled" : ""}><span><strong>${esc(token(t) + " · " + t.title)}</strong>
    <small>${esc(scope(t))} · Effective P${effectiveRank(t)} · ${esc(t.status)} ${t.conflicts.length ? "· overlaps #" + t.conflicts.join(", #") : ""}</small></span></label>`;
   })
   .join("")}</div>
 <label class="field">Provider<select id="provider">${opt("codex", "Codex · browser + native chat", "codex")}${opt("claude", "Claude · native chat", "codex")}</select></label>
 <label class="field">${extra ? "Role for this agent" : "Common focus (optional)"}<input maxlength="256" id="focus" autocomplete="off"></label>
 <p id="assign-count"></p>${box("Paths coordinate work in the same checkout. Use a separate worktree when isolation is required.", "soft", "shield")}`,
    actionButton("Review assignment", "assign-preview", "", true),
    { extra },
    "wide",
  );
  updateSelection();
}
function picks() {
  return $$("[data-assign]:checked").map((e) => task(e.dataset.assign));
}
function updateSelection() {
  const list = picks(),
    ok = list.length && list.length <= Math.min(s.slots, 8);
  const overlap = list.find(
    (t, i) => t.conflicts.length || list.slice(i + 1).some((o) => sameArea(o.project, t.project)),
  );
  const role = dialogData.extra && !$("#focus").value.trim(),
    bad = list.find((t) => !["Ready", ...(dialogData.extra ? ["Active", "Review"] : [])].includes(t.status));
  $("#assign-count").textContent =
    `${list.length} selected · ${!ok ? "Select up to " + Math.min(s.slots, 8) : role ? "Enter a distinct role" : overlap ? "Scope conflict with " + token(overlap) : bad ? "Not ready · " + token(bad) : "No scope conflicts"}`;
  $('[data-op="assign-preview"]').disabled =
    !canWrite() || !ok || !!overlap || role || !!bad || dialogData.revision !== s.revision;
}
function reviewResult(r) {
  const t = task(r.key);
  const live = s.runs.filter((a) => a.key === r.key && a.active);
  const events = s.events.filter((e) => e.task === t.num && e.proof && live.some((a) => a.id === e.run));
  const valid = live.length && t.status === "Review" && live.every((a) => !a.review_issue);
  dialog(
    "Review result",
    `<h3>${esc(t.title)}</h3>${live.map((a) => `<div class="block">${label(a.provider + " · Chat " + a.pane)}${evidence(a, true)}</div>`).join("")}
 ${t.status === "Review" ? "" : box("Every assigned chat must request review before acceptance.", "warn", "warning")}`,
    actionButton("Review acceptance", "result-preview", "", !valid || !canWrite()),
    { task: t.num, evidence: events.map((e) => e.id) },
    "wide",
  );
}
function noteDialog(action, key) {
  ready();
  const r = run(key),
    g = s.plan.gaps[+key],
    t = task(key);
  const [title, body, max] = {
    analyze: ["Start analysis", s.plan.title, 1200],
    changes: ["Request changes", r?.name, 6000],
    release: ["Release hold", t?.hold, 500],
    sethold: ["Place owner hold", t?.title, 256],
    resolve: [s.resolved.has(+key) ? "Reopen finding" : "Resolve finding", g?.finding, 500],
  }[action];
  dialog(
    title,
    `<p>${esc(body)}</p><label class="field">${action === "analyze" ? "Owner focus (optional)" : action === "changes" ? "Message to " + esc(r.provider) + " · Chat " + r.pane : action === "sethold" ? "What is blocking this ticket?" : "Record the decision"}
 <textarea autofocus id="decision" maxlength="${max}" rows="4"></textarea></label>`,
    actionButton("Review", "note-preview"),
    { action, key, target: r?.target },
  );
}
function notePreview() {
  const { action, key, target } = dialogData;
  const value = $("#decision").value.trim();
  const line = value.replace(/[\n\r\t]+/g, " ");
  if (action === "analyze") return preview({ type: "analyze", focus: line });
  if (action === "changes") return preview({ type: "message", run: key, target, text: value, revise: true });
  if (action === "sethold") return preview({ type: "set_hold", task: task(key).num, note: line });
  if (action === "release") return preview({ type: "release_hold", task: task(key).num, note: line });
  return preview({ type: "decide_gap", index: +key, resolved: !s.resolved.has(+key), note: line });
}
function searchResults(q) {
  const matches = [];
  const add = (op, key, title, meta) =>
    matches.push(
      `<button ${attr(op, key)}><span><b>${esc(title)}</b><small>${esc(meta)}</small></span>${icon("right")}</button>`,
    );
  for (const r of s.runs)
    if ([r.name, r.provider, r.short].join(" ").toLowerCase().includes(q))
      add("openrun", r.id, r.name, r.provider + " · Chat " + r.pane);
  for (const t of s.tasks) if (taskMatch(t, q)) add("task", t.key, t.title, token(t) + " · " + scope(t));
  s.plan.gaps.forEach((g, i) => {
    if (g.finding.toLowerCase().includes(q))
      add("showgap", i, g.finding, cap(g.severity) + " · Gap " + (i + 1));
  });
  for (const [n, t] of s.plan.sections)
    if (t.toLowerCase().includes(q) && matches.length < 100) add("line", n, t, "Source · L" + n);
  $("#matches").innerHTML =
    matches.slice(0, 100).join("") || blank("No matches", "Try a different search.", "search");
}
