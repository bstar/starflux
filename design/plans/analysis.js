const cap = (s) => s.slice(0, 1).toUpperCase() + s.slice(1);
const sectionOf = (l) =>
  Math.max(
    0,
    s.plan.sections.findLastIndex(([n]) => n <= l),
  );
function references(i) {
  return s.refs.get(i) || { tasks: [], gaps: [] };
}
function cite(line, full = false) {
  return line === 0
    ? pill("Plan-wide")
    : btn((full ? "Source L" : "Line ") + line, "line", line, "btn mini", "plan", !s.current);
}
function firstRisk() {
  const order = ["critical", "high", "medium", "low"];
  const i = s.plan.gaps
    .map((g, i) => ({ i, level: order.indexOf(g.severity) }))
    .filter((x) => !s.resolved.has(x.i))
    .sort((a, b) => a.level - b.level)[0]?.i;
  if (i == null) return "";
  const g = s.plan.gaps[i];
  return `<div class="first-risk"><div class="spread"><h3>${icon("warning", 16)}Highest open risk</h3>${badge(cap(g.severity))}</div><p>${esc(g.finding)}</p><div class="tools">${btn("Review gap", "showgap", i, "btn mini", "right")}${cite(g.line)}</div></div>`;
}
function paragraphs(summary) {
  const chunks = [];
  for (const sentence of summary.split(/(?<=[.!?])\s+(?=[A-Z])/)) {
    const ix = chunks.length - 1;
    if (ix < 0 || chunks[ix].length + sentence.length > 246) chunks.push(sentence);
    else chunks[ix] += " " + sentence;
  }
  return chunks;
}
function planIntro() {
  const p = s.plan,
    sections = p.sections.length,
    linked = s.refs.size;
  const metrics = [
    [s.groups.length, "Milestones", "tab", "Milestones"],
    [p.tasks.length, "Proposed tasks", "page", "tasks"],
    [s.tasks.filter(hold).length, "Owner holds", "filter", "On hold"],
    [p.gaps.length - s.resolved.size, "Open gaps", "tab", "Gaps"],
    [linked + "/" + sections, "Sections linked", "tab", "Coverage"],
  ];
  return `<div class="metrics">${metrics.map(([n, label, op, v]) => `<button ${attr(op, v)}><b>${n}</b><small>${label}</small>${icon("right", 15)}</button>`).join("")}</div>
 <div class="intro"><section class="panel reading"><h2>${icon("analysis", 18)}Assessment</h2><div class="prose">${paragraphs(
   p.summary,
 )
   .map((text) => `<p>${esc(text)}</p>`)
   .join("")}</div>
 <div class="tools">${btn("Read source", "line", 1, "btn", "plan")}${btn("Inspect gaps", "tab", "Gaps", "btn", "warning")}${s.analyst ? btn("Analyst", "tab", "Analyst", "btn", "activity") : ""}</div>
 <div class="doc-info"><span>${esc(p.source || p.title)}</span><span>${p.lines.length} lines ${p.hash ? `· <span title="${esc(p.hash)}">SHA-256 ${esc(p.hash.slice(0, 12))}…</span>` : ""}</span></div></section>
 <section class="panel workflow"><h2>${icon("shield", 17)}Owner review</h2>${[
   [s.approved, "Approve the analysis", "Accept this proposal for task creation."],
   [s.tasks.some((t) => t.created), "Create selected tasks", "Include missing prerequisites. Keep holds."],
   [s.runs.some((r) => r.task != null), "Assign ready work", "Check scope and choose an agent for each run."],
 ]
   .map(
     ([ok, title, p], i) =>
       `<div class="step"><span class="stamp ${ok ? "ok" : ""}">${ok ? icon("check") : i + 1}</span><div><strong>${title}</strong><p>${p}</p></div></div>`,
   )
   .join("")}
 ${s.approved ? (!s.tasks.some((t) => t.created) ? btn("Choose tasks", "page", "tasks", "btn", "tasks") : btn("View work", "page", "overview", "btn", "overview")) : btn("Inspect proposed tasks", "page", "tasks", "btn", "tasks")}${firstRisk()}</section></div>`;
}
function milestones() {
  return `<section class="panel">${s.groups
    .map((m, i) => {
      const ts = groupTasks(m),
        h = ts.filter(hold).length;
      return `<button ${attr("milestone", i)} class="mile-row"><span class="stamp">${esc(groupCode(ts[0]))}</span><span><b>${esc(groupName(m))}</b><small>${count(ts.length, "task")} · ${count(ts.filter((t) => t.priority === 0).length, "urgent task")} · ${h} on hold</small></span><span class="mini-seg">${ts.map((t) => `<i class="${tone(status(t))}" title="${esc(status(t))}"></i>`).join("")}</span><span class="narrow-count">${ts.filter((t) => t.done).length} / ${ts.length}</span>${icon("right")}</button>`;
    })
    .join("")}</section>`;
}
function gaps() {
  const g = s.plan.gaps[u.issue];
  const sorted = s.plan.gaps
    .map((item, i) => ({ ...item, i }))
    .sort(
      (a, b) =>
        ["critical", "high", "medium", "low"].indexOf(a.severity) -
          ["critical", "high", "medium", "low"].indexOf(b.severity) || a.line - b.line,
    );
  if (!g) return blank("No gaps", "This plan has no recorded gaps.", "check");
  const resolved = s.resolved.has(u.issue);
  return `<div class="columns issues"><section class="panel task-list">${sorted.map((a) => `<button class="gap-row ${a.i === u.issue ? "chosen" : ""}" ${attr("gap", a.i)}><span class="meta">${badge(cap(a.severity))}<span class="mono">${a.line ? "L" + a.line : "Plan"}</span>${s.resolved.has(a.i) ? badge("Resolved") : ""}</span><span>${esc(a.finding)}</span></button>`).join("")}</section>
 <section class="panel inspector right-rail"><div class="inspect-content"><div class="spread">${badge(cap(g.severity))}${cite(g.line, true)}</div>
 <h2>Gap ${String(u.issue + 1).padStart(2, "0")}</h2><p>${esc(g.finding)}</p>
 <div class="block">${label("Proposed resolution")}<p>${esc(g.recommendation)}</p></div>
 <div class="block">${label("Owner record")}${resolved ? `<p>${esc(decisionNote(u.issue))}</p>` : ""}${s.approved ? btn(resolved ? "Reopen gap" : "Record resolution", "resolve", u.issue, "btn", "proof", !canWrite()) : box("The analysis is awaiting owner approval. Resolving a gap is a separate action.")}</div>
 <div class="block">${label("Tasks in this source section")}${
   g.line
     ? linkList(
         references(sectionOf(g.line)).tasks.map((t) => t.key),
         "No task is anchored to this section.",
       )
     : "Plan-wide finding"
 }</div></div></section></div>`;
}
function coverage() {
  return `<section class="panel coverage"><div class="panel-head">${icon("branch")}<span>Links trace proposals to the source. Each requirement still needs verification.</span></div>${coveragePages()}${s.plan.sections
    .slice(u.coveragePage * 150, u.coveragePage * 150 + 150)
    .map(([line, title], j) => {
      const i = u.coveragePage * 150 + j;
      const ref = references(i),
        n = ref.tasks.length,
        m = ref.gaps.length;
      return `<button ${attr("line", line)} class="cover-row"><span class="mono">L${line}</span><strong>${esc(title)}</strong><span>${n + m ? count(n, "task") + " · " + count(m, "gap") : "Unmapped"}</span>${icon("right")}</button>`;
    })
    .join("")}</section>`;
}
function renderLine(line) {
  const text = esc(line);
  if (text.length > 12000) return text;
  if (/^#/.test(line)) return `<strong>${text.replace(/^#+\s*/, "")}</strong>`;
  return text.replace(/\*\*(.+?)\*\*/g, "<b>$1</b>").replace(/`([^`]+)`/g, "<code>$1</code>") || "&nbsp;";
}
function source() {
  if (!s.document) return blank("No accepted source", "Review the document proposal first.", "book");
  const p = s.plan,
    z = u.section,
    section = p.sections[z],
    first = z === 0 ? 1 : section[0],
    last = (p.sections[z + 1]?.[0] || p.lines.length + 1) - 1,
    refs = references(z);
  const start = first + Math.max(0, Math.floor((u.line - first) / 400)) * 400,
    end = Math.min(last, start + 399);
  const found = u.findSource.trim()
    ? p.lines
        .map((value, j) => [j + 1, value])
        .filter(([, value]) => value.toLowerCase().includes(u.findSource.trim().toLowerCase()))
    : p.sections;
  const begin = Math.max(0, Math.min(found.length - 600, found.findIndex((x) => x[0] >= u.line) - 300));
  const matches = found
    .slice(begin, begin + 600)
    .map(
      ([n, txt], i) =>
        `<button ${attr("jump", n)} class="source-link ${u.findSource.trim() ? (n === u.line ? "chosen" : "") : i + begin === z ? "chosen" : ""}"><span>L${n}</span><span>${esc(txt.slice(0, 180))}</span></button>`,
    )
    .join("");
  return `${banner("Source plan", p.title, btn("Analysis", "page", "analysis", "btn", "analysis"))}
 <div class="columns document"><div class="panel outline"><div class="filter-bar">${searchField("source-filter", u.findSource, "Find in source")}<div class="secondary">${u.findSource.trim() ? count(found.length, "matching line") : count(p.sections.length, "section") + " · " + count(p.lines.length, "line")}</div></div><div class="task-list">${begin ? btn("Earlier matches", "jump", found[begin - 1][0], "btn mini") : ""}${matches || blank("No matches", "Try another phrase.", "search")}${begin + 600 < found.length ? btn("More matches", "jump", found[begin + 600][0], "btn mini") : ""}</div></div>
 <article class="panel doc-read"><div class="panel-head"><span class="mono">L${start}–${end}</span><span class="edge"></span>${btn("Previous", "jump", Math.max(1, start > first ? start - 400 : p.sections[z - 1]?.[0] || 1), "btn mini", "left", start === 1)}${btn("Next", "jump", end + 1, "btn mini", "right", end >= p.lines.length)}</div>
 <div class="right-rail"><div class="doc-text">${p.lines
   .slice(start - 1, end)
   .map(
     (txt, i) =>
       `<div data-line="${start + i}" class="line ${txt.startsWith("#") ? "heading" : ""} ${start + i === u.line ? "highlight" : ""}"><button ${attr("refline", start + i)} title="Show references for this section">${start + i}</button><span>${renderLine(txt)}</span></div>`,
   )
   .join("")}</div>
 <div id="ref-list">${label("Linked proposals in this section")}${linkList(
   refs.tasks.map((t) => t.key),
   "No linked tasks.",
 )}${refs.gaps.map((g) => btn("Gap " + (g.j + 1) + " · " + cap(g.severity) + " · L" + g.line, "showgap", g.j, "btn mini", "warning")).join("")}</div></div></article></div>`;
}
function revealLine() {
  const rail = $(".doc-read .right-rail"),
    line = $(".highlight");
  if (rail && line) {
    const target = line.getBoundingClientRect().top - rail.getBoundingClientRect().top + rail.scrollTop;
    rail.scrollTop = target < 155 ? 0 : target - 76;
  }
  const list = $(".outline .task-list"),
    el = $(".source-link.chosen");
  if (list && el)
    list.scrollTop +=
      el.getBoundingClientRect().top - list.getBoundingClientRect().top - list.clientHeight / 3;
  if (innerWidth < 801 && line) {
    if (line.getBoundingClientRect().top - $(".doc-read").getBoundingClientRect().top < 310)
      $(".doc-read").scrollIntoView({ block: "start" });
    else line.scrollIntoView({ block: "center" });
  }
}

function coveragePages() {
  const pages = Math.ceil(s.plan.sections.length / 150);
  return pages < 2
    ? ""
    : `<div class="tools">${btn("Previous", "coverage", u.coveragePage - 1, "btn mini", "left", !u.coveragePage)} Page ${u.coveragePage + 1} of ${pages} ${btn("Next", "coverage", u.coveragePage + 1, "btn mini", "right", u.coveragePage + 1 >= pages)}</div>`;
}
function decisionNote(i) {
  const events = s.events.slice().reverse();
  const decision = events.find(
    (e) => e.title === "Approve analysis" || e.note.startsWith("Finding " + (i + 1) + " · "),
  );
  return decision?.note.startsWith("Finding ") ? decision.note : "Resolved by the owner.";
}
function changes() {
  const before = s.analysis.accepted,
    after = s.analysis.draft;
  const earlier = new Map(before.tasks.map((t) => [t.key, t])),
    later = new Map(after.tasks.map((t) => [t.key, t]));
  const changes = [];
  for (const key of uniq([...later.keys(), ...earlier.keys()])) {
    const a = earlier.get(key),
      b = later.get(key);
    if (JSON.stringify(a) === JSON.stringify(b)) continue;
    const fields = [
      "title",
      "project",
      "priority",
      "milestone",
      "line",
      "needs",
      "brief",
      "acceptance",
      "hold",
    ].filter((f) => JSON.stringify(a?.[f]) !== JSON.stringify(b?.[f]));
    const diff = fields
      .map(
        (f) =>
          `<div class="diff"><strong>${cap(f)}</strong><span>${esc(a?.[f] ?? "—")}</span><span>${esc(b?.[f] ?? "—")}</span></div>`,
      )
      .join("");
    changes.push(
      `<details class="diff-row"><summary>${badge(a ? (b ? "Review" : "Blocked") : "Ready", a ? (b ? "Changed" : "Removed") : "New")} ${esc(key + " · " + (b || a).title)}</summary>${diff}</details>`,
    );
  }
  return `<section class="panel">${box(count(changes.length, "task change") + " · Approved on the left, proposed on the right. Existing queue entries keep their saved text and dependencies.", "soft", "branch")}${changes.join("")}</section>`;
}
function analystView() {
  if (!s.analyst) return "";
  const a = s.analyst;
  return `<div class="columns agents"><div class="stack"><section class="panel roster"><div class="panel-head">${icon("analysis")} Planning chat</div>${agentRow(a)}</section>
 <section class="panel reading"><h2>${esc(s.status)}</h2><p>${esc(a.focus || s.plan.title)}</p>
 ${s.report ? `<p>${s.report.tasks.length} proposals · ${s.report.gaps.length} findings</p><p>${esc(s.report.summary)}</p>` : ""}
 ${btn("Review analysis", "tab", "Summary", "btn", "analysis")}</section></div>${runPanel(a)}</div>`;
}
function analysis() {
  const p = s.plan;
  const views = {
    Summary: planIntro,
    Milestones: milestones,
    Gaps: gaps,
    Recommendations: () =>
      `<section class="panel recs">${p.recommendations.map((a, i) => `<article><span class="stamp">${i + 1}</span><p>${esc(a.replace(/^\d+\.\s*/, ""))}</p></article>`).join("") || blank("No recommendations", "The report has none.", "book")}</section>`,
    Coverage: coverage,
  };
  if (s.analyst) views.Analyst = analystView;
  if (s.analysis.draft && s.analysis.accepted) views.Changes = changes;
  if (!Object.hasOwn(views, u.tab)) u.tab = "Summary";
  let controls = s.approved
    ? badge("Done", "Approved") + btn("View tasks", "page", "tasks", "btn", "tasks")
    : "";
  if (s.analysis.draft && u.edition === "draft")
    controls =
      btn(
        "Review & approve",
        "approve",
        "",
        "btn primary",
        "shield",
        !canWrite() || !s.report?.complete || !s.current,
      ) + btn("Discard analysis", "discard", "", "btn", "cross", !canWrite());
  else if (s.document && !s.draft_document && !s.analyst?.active && !s.analysis.draft)
    controls += btn(
      s.report ? "Reanalyze" : "Start analysis",
      "analyze",
      "",
      "btn",
      "analysis",
      !canWrite() || !s.slots,
    );
  if (s.draft_document) controls += btn("Review document", "document", "", "btn", "book");
  const heading = banner("Analysis", p.title, controls);
  const edition =
    s.analysis.draft && s.analysis.accepted
      ? groupTabs(
          [
            ["draft", "Proposed"],
            ["accepted", "Approved"],
          ],
          u.edition,
          "edition",
        )
      : "";
  if (!s.report)
    return (
      heading +
      (s.analyst
        ? analystView()
        : blank(
            "No analysis yet",
            "Start a planning chat to break the accepted document into milestones and reviewable tasks.",
            "analysis",
          ))
    );
  return (
    heading +
    `<div class="snapshot-line">${icon("branch", 15)}<span>${s.report.complete ? (s.approved ? "Approved report" : "Proposed report") : "Analysis in progress"} · Library ${s.library_revision} · Queue ${s.queue_revision} · ${count(s.raw.tasks.length, "queued task")}</span>${edition}</div>` +
    (!s.current
      ? box(
          "This report refers to a different source revision. Reanalyze the accepted document.",
          "warn",
          "warning",
        )
      : "") +
    `<div class="tabs-row">${groupTabs(
      Object.keys(views).map((name) => [name, name]),
      u.tab,
      "tab",
    )}</div>${views[u.tab]()}`
  );
}
