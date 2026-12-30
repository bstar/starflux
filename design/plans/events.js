async function activate(op, k) {
  if (op.startsWith("board-")) return boardAction(op.slice(6), k);
  const i = Number(k);
  const r = s ? run(k) : null;
  if (["page", "task", "openrun", "showgap", "line", "maptask", "switch", "connect"].includes(op))
    closeDialog();
  switch (op) {
    case "pair":
      return pair();
    case "copy-code":
      return copyPairCode();
    case "choose":
      return chooseInitial();
    case "switcher":
      return switcher();
    case "switch": {
      const [folder, id] = k.split("/");
      return selectPlan(folder, Number(id));
    }
    case "theme":
      document.documentElement.dataset.theme =
        document.documentElement.dataset.theme === "light" ? "dark" : "light";
      attach();
      break;
    case "sidebar":
      menu = !menu;
      attach();
      break;
    case "options":
      return settings();
    case "connect":
      reconnect();
      break;
    case "refresh":
      await refresh();
      break;
    case "dismiss":
      closeDialog();
      break;
    case "receipt":
      await checkReceipt(k);
      break;
    case "inspected": {
      const key = keyOf(s.folder.id, s.id);
      if (pending.get(key) === k) pending.delete(key);
      const r = receipts.get(k);
      if (r) {
        r.terminal = true;
        delete r.text;
        delete r.draftId;
      }
      closeDialog();
      await refresh();
      break;
    }
    case "page":
      show(k);
      break;
    case "edition":
      u.edition = k;
      u.board = newBoard();
      u.issue = 0;
      u.mark.clear();
      project(s.raw, s.plan.lines);
      attach();
      break;
    case "tab":
      show("analysis", { tab: k, detail: "events" });
      break;
    case "task":
      openTask(k);
      focusDetail();
      break;
    case "external":
      toast(task(k).title + " · " + task(k).status);
      break;
    case "maptask":
      show("map", { task: k });
      break;
    case "filter":
      show("tasks", { filter: k, group: "All", q: "" });
      break;
    case "milestone":
      show("tasks", { group: s.groups[i], filter: "All", q: "" });
      break;
    case "resetfilter":
      show("tasks", { group: "All", filter: "All", q: "" });
      break;
    case "selectall":
      filtered().forEach((t) => u.mark.add(t.key));
      attach();
      break;
    case "clear":
      u.mark.clear();
      attach();
      break;
    case "gap":
    case "showgap":
      show("analysis", { tab: "Gaps", issue: i });
      focusDetail();
      break;
    case "line":
      jumpSource(i);
      break;
    case "jump":
      show("plan", { line: i, section: sectionOf(i) });
      break;
    case "refline":
      $("#ref-list")?.scrollIntoView({ block: "center" });
      break;
    case "coverage":
      show("analysis", { coveragePage: i });
      break;
    case "run":
      openRun(k, "events", u.page);
      break;
    case "openrun":
      openRun(k);
      break;
    case "trace":
      trace(k);
      break;
    case "runfilter":
      u.sub = k;
      attach();
      break;
    case "detail":
      u.detail = k;
      attach();
      remember();
      break;
    case "held":
      u.inbox = k;
      attach();
      remember();
      focusDetail();
      break;
    case "attention":
      openRun(k, r.state === "Review" ? "proof" : "events", "inbox");
      break;
    case "search":
      dialog(
        "Find in this plan",
        searchField("find", "", "Agent, task, key, risk or section") +
          '<div id="matches" class="switch-list"></div>',
      );
      searchResults("");
      $("#find").focus();
      break;
    case "document":
      dialog(
        "Review document",
        `<h3>${esc(s.draft_document.title)}</h3><pre class="preserve">${esc(s.draft_document.markdown)}</pre>`,
        actionButton("Review acceptance", "accept-doc", "", !canWrite()),
        {},
        "wide",
      );
      break;
    case "accept-doc":
      return preview({ type: "accept_document" });
    case "approve":
      return preview({ type: "approve_analysis" });
    case "discard":
      return preview({ type: "discard_analysis" });
    case "create":
      return preview({ type: "create_tasks", keys: k ? [k] : [...u.mark].filter((a) => !task(a).created) });
    case "sethold":
    case "release":
    case "resolve":
    case "changes":
    case "analyze":
      return noteDialog(op, k);
    case "note-preview":
      return notePreview();
    case "assign":
      return launchDialog(k);
    case "assign-preview":
      return preview({
        type: "assign",
        tasks: picks().map((t) => t.num),
        provider: $("#provider").value,
        focus: $("#focus").value.trim(),
      });
    case "manage":
      dialog(
        "Manage chat",
        `<p>${esc(r.name)} · ${esc(r.provider)} · Chat ${r.pane}</p><p>Stopping closes this provider session. Partial changes stay on disk.</p>`,
        actionButton("Review stop", "stop", k, !canWrite() || !!r.queued),
        { target: r.target },
      );
      break;
    case "stop":
      return preview({ type: "stop", run: k, target: dialogData.target });
    case "prepare":
      return preview({
        type: "message",
        run: k,
        target: r.target,
        text: drafts.get(draftKey(r)) || "",
        revise: false,
      });
    case "withdraw":
      return preview({ type: "withdraw", run: k, target: r.target, operation: r.queued });
    case "review":
      reviewResult(r);
      break;
    case "result-preview":
      return preview({ type: "accept_result", task: dialogData.task, evidence: dialogData.evidence });
    case "commit":
      return commit();
  }
}
function act(op, key = "") {
  activate(op, key).catch(errorMessage);
}
document.addEventListener("click", (e) => {
  userActivity();
  const b = e.target.closest("[data-op]");
  if (!b) {
    const card = e.target.closest(".sb-card");
    if (card && getSelection()?.isCollapsed) act("board-ticket", card.dataset.ticket);
    return;
  }
  if (!b.disabled) act(b.dataset.op, b.dataset.key || "");
});
document.addEventListener("input", (e) => {
  const field = e.target,
    v = field.value;
  switch (field.id) {
    case "board-search":
      u.board.lane = null;
      u.board.search = v;
      attach();
      break;
    case "sprint-name":
    case "sprint-capacity":
      updateSprint();
      break;
    case "dep-search":
      for (const row of $$("[data-dep]")) row.hidden = !taskMatch(task(row.dataset.dep), v);
      break;
    case "find":
      searchResults(v.trim().toLowerCase());
      break;
    case "message": {
      const r = run(field.dataset.run);
      if (!r) return;
      drafts.set(draftKey(r), v);
      $('[data-op="prepare"]').disabled = !v.trim() || !canWrite() || r.phase === "starting";
      break;
    }
    case "task-filter":
      u.q = v;
      attach();
      $(".task-list").scrollTop = 0;
      break;
    case "log-filter":
      u.logq = v;
      attach();
      break;
    case "source-filter":
      u.findSource = v;
      attach();
      $(".task-list").scrollTop = 0;
      break;
    case "focus":
      updateSelection();
      break;
  }
});
document.addEventListener("change", (e) => {
  const el = e.target,
    v = el.value;
  if (el.dataset.sprintKey !== undefined) updateSprint();
  if (el.dataset.boardFilter) {
    u.board.lane = null;
    u.board[el.dataset.boardFilter] = v;
    attach();
    return;
  }
  if (el.dataset.mark !== undefined) {
    if (el.checked) u.mark.add(el.dataset.mark);
    else u.mark.delete(el.dataset.mark);
    attach();
    $$("[data-mark]")
      .find((n) => n.dataset.mark === el.dataset.mark)
      ?.focus({ preventScroll: true });
  }
  if (el.dataset.assign !== undefined) updateSelection();
  if (el.id === "evidence-ok")
    $('[data-op="commit"]').disabled = !canWrite() || !el.checked || dialogData.revision !== s.revision;
  if (el.id === "task-group" || el.id === "task-status") {
    u[el.id === "task-group" ? "group" : "filter"] = v;
    attach();
    $(".task-list").scrollTop = 0;
  }
  if (el.id === "focus-task") show("map", { task: v });
});
modal.addEventListener("cancel", (e) => {
  e.preventDefault();
  closeDialog();
});
document.addEventListener("keydown", (e) => {
  userActivity();
  if (modal.open || !s || e.isComposing) return;
  if (e.key === "Escape" && menu) {
    menu = false;
    attach();
    return;
  }
  if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && e.target.id === "message") {
    e.preventDefault();
    $('[data-op="prepare"]')?.click();
    return;
  }
  if (e.ctrlKey || e.altKey || e.metaKey || e.target.matches("textarea,input,select")) return;
  if (e.key === "/") {
    e.preventDefault();
    act("search");
  }
});
addEventListener("online", () => {
  if (s) reconnect();
});
addEventListener("offline", offline);
addEventListener("resize", () => {
  if (u?.page === "map") queueMap();
});
pair();
