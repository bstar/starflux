// Board facets are projections of the current plan. A proposal is still a
// proposal, including when the owner sizes it or plans it into a sprint.
const ticketTypes = ["Task", "Chore", "Testing"];
const ticketRisks = ["Low", "Medium", "High", "Critical"];
const estimates = [1, 2, 3, 5, 8, 13, 21];
const treeLevels = ["Epic", "Feature", "Story"];
const workflow = ["Backlog", "Ready", "In progress", "Blocked", "Review", "Done"];
const boardGroups = {
  workflow: "Workflow",
  kind: "Ticket type",
  epic: "Epic",
  sprint: "Sprint",
  risk: "Risk",
};
const boardSorts = {
  priority: "Priority",
  impact: "Unlocks most",
  risk: "Highest risk",
  size: "Largest first",
  plan: "Plan order",
};
const onBoard = () => u?.page === "board";
const newBoard = () => ({
  layout: "cards",
  by: "",
  sort: "priority",
  search: "",
  sprint: "",
  risk: "",
  kind: "",
  project: "",
  state: "",
  quick: "all",
  path: [],
  expanded: new Set(),
  selected: new Set(),
  lane: null,
  filters: false,
});
const shape = (kind) => ({ Task: "ticket", Chore: "chore", Testing: "testing" })[kind];
const groupTickets = (tickets, read) => {
  const out = new Map();
  for (const a of tickets) {
    const k = read(a);
    if (!out.has(k)) out.set(k, []);
    out.get(k).push(a);
  }
  return out;
};
function inferKind(title) {
  if (
    /^(?:audit|baseline|benchmark|check|compare|evaluate|exercise|investigate|measure|profile|prove|qualify|rehearse|simulate|test|validate|verify)\b/i.test(
      title,
    )
  )
    return "Testing";
  if (
    /^(?:assign|choose|clean|decide|document|establish|maintain|map|migrate|prepare|ratify|reconcile|refactor|review|select|set|standardize|update|upgrade)\b/i.test(
      title,
    )
  )
    return "Chore";
  return "Task";
}
function sourcePaths(lines) {
  // Read the heading stack once. A heading with no prose before its first
  // subsection is still a useful parent. Ignore headings in fenced examples.
  const stack = [],
    paths = new Map();
  let fence = "";
  for (let i = 0; i < lines.length; i++) {
    const text = lines[i].trim();
    if (fence) {
      if (text.startsWith(fence)) fence = "";
      continue;
    }
    if (/^(```|~~~)/.test(text)) {
      fence = text.slice(0, 3);
      continue;
    }
    const match = text.match(/^(#{1,6})\s+(.+)/);
    if (!match) continue;
    const d = match[1].length;
    stack.length = d;
    stack[d - 1] = match[2]
      .replace(/\s*#+$/, "")
      .replace(/^\d+(?:\.\d+)*\.?\s+/, "")
      .trim();
    paths.set(i + 1, stack.slice(1).filter(Boolean));
  }
  return [...paths];
}
function ticketDefaults(t, headings, mapped, open, saved) {
  const parts = t.stale ? [] : headings.findLast(([n]) => n <= t.line)?.[1] || [];
  const result = t.acceptance?.split(/(?<=[.!?])\s/)[0]?.trim();
  const outcome = result && result !== "See the saved task brief." ? result : t.title;
  const epic = t.milestone,
    feature = parts[0] || t.project || "General work";
  const story = parts.length > 1 ? parts.at(-1) : outcome;
  const kind = inferKind(t.title);
  // Relative sizing uses only observable scope signals. No hours, velocity or
  // probability are inferred. A saved estimate always wins.
  const sizing = [];
  if (t.needs.length) sizing.push("has prerequisites");
  if (t.needs.length >= 3) sizing.push("three or more inputs");
  if (!t.project) sizing.push("folder-wide scope");
  if ((t.brief?.length || 0) + (t.acceptance?.length || 0) >= 300) sizing.push("extended acceptance scope");
  if (t.needs.some((k) => !task(k).external && task(k).project !== t.project))
    sizing.push("cross-project work");
  const points = estimates[Math.min(5, sizing.length + ((saved.kind ?? kind) === "Chore" ? 0 : 1))];
  const reasons = [];
  let level = 0;
  function risk(n, why) {
    level = Math.max(level, n);
    reasons.push(why);
  }
  if (open.some((x) => x.external && x.status === "Unresolved")) risk(2, "missing prerequisite");
  if (t.stale) risk(2, "earlier source revision");
  if (t.hold && !t.done) risk(2, "owner decision pending");
  if (t.status === "Blocked" && !open.length && !t.hold) risk(2, "agent blocker");
  if (t.conflicts?.length && !t.done) risk(1, "overlapping assignment");
  if (t.needs.length >= 2) risk(1, "multiple dependencies");
  if (t.after.length >= 2) risk(t.after.length >= 4 ? 2 : 1, "other tickets depend on this work");
  if ((saved.points ?? points) >= 8) risk(1, "large estimate");
  if (mapped.length)
    risk(
      Math.max(...mapped.map((g) => Math.max(0, ticketRisks.indexOf(cap(g.severity))))),
      "open finding on the source line",
    );
  return { epic, feature, story, kind, points, risk: ticketRisks[level], sprint: "", reasons, sizing };
}
function buildTickets() {
  const b = u.board,
    headings = sourcePaths(s.plan.lines);
  const gaps = groupTickets(
    s.plan.gaps.map((g, n) => ({ ...g, n })).filter((g) => !s.resolved.has(g.n) && g.line),
    (g) => g.line,
  );
  const agents = groupTickets(
    s.runs.filter((r) => r.active),
    (r) => r.key,
  );
  s.tickets = s.tasks.map((t, index) => {
    const open = needs(t);
    const mapped = t.stale ? [] : gaps.get(t.line) || [];
    const book = s.planning?.tickets;
    const saved = !t.stale && book && Object.hasOwn(book, t.key) ? book[t.key] : {};
    const suggested = ticketDefaults(t, headings, mapped, open, saved);
    const ticket = { t, index, key: t.key, open, suggested, saved, mapped, agents: agents.get(t.key) || [] };
    for (const field of ["epic", "feature", "story", "kind", "points", "risk", "sprint"])
      ticket[field] = saved[field] ?? suggested[field];
    ticket.path = [ticket.epic, ticket.feature, ticket.story];
    ticket.blocked = !t.done && !!(open.length || t.hold || t.status === "Blocked" || t.conflicts?.length);
    ticket.lane = ticket.blocked
      ? "Blocked"
      : !t.created
        ? "Backlog"
        : t.status === "Active"
          ? "In progress"
          : t.status;
    ticket.text = [
      ticket.kind,
      ...ticket.path,
      ticket.sprint,
      ticket.risk,
      ...ticket.agents.map((a) => a.provider + " " + a.short),
    ]
      .join(" ")
      .toLowerCase();
    return ticket;
  });
  s.ticketByKey = new Map(s.tickets.map((a) => [a.key, a]));
  if (!b.by) b.by = s.tickets.some((a) => a.t.created) ? "workflow" : "kind";
  for (const k of b.selected) if (!s.ticketByKey.has(k)) b.selected.delete(k);
  if (b.path.length && !s.tickets.some((a) => inPath(a, b.path))) b.path = [];
  if (b.sprint && b.sprint !== "-" && !s.tickets.some((a) => a.sprint === b.sprint.slice(1))) b.sprint = "";
  if (b.project && !s.tickets.some((a) => scope(a.t) === b.project)) b.project = "";
}
const inPath = (a, path) => path.every((n, i) => a.path[i] === n);
const highRisk = (a) => ["High", "Critical"].includes(a.risk);
const pointSum = (list) => list.reduce((sum, a) => sum + a.points, 0);
const pointLabel = (list) =>
  (list.some((a) => !a.saved.points) ? "≈" : "") + pointSum(list).toLocaleString() + " pt";
const boardQuick = {
  all: () => true,
  blocked: (a) => a.blocked,
  holds: (a) => !!a.t.hold && !a.t.done,
  high: highRisk,
  clear: (a) =>
    !a.blocked && !a.t.done && !a.t.stale && !a.agents.length && (!a.t.created || a.t.status === "Ready"),
  done: (a) => a.t.done,
  selected: (a) => u.board.selected.has(a.key),
};
const boardRiskIndex = (a) => ticketRisks.indexOf(a.risk);
function orderedTickets(list) {
  const sort = u.board.sort;
  const priority = (a, b) => effectiveRank(a.t) - effectiveRank(b.t) || a.index - b.index;
  if (sort === "impact")
    for (const a of list) {
      if (a.impact == null) a.impact = via(a.t, "after").size;
    }
  return list.sort((a, b) => {
    if (sort === "plan") return a.index - b.index;
    const diff =
      sort === "size"
        ? b.points - a.points
        : sort === "risk"
          ? boardRiskIndex(b) - boardRiskIndex(a)
          : sort === "impact"
            ? b.impact - a.impact
            : 0;
    return diff || priority(a, b);
  });
}
function boardMatches(b) {
  const q = b.search.toLowerCase().trim();
  return s.tickets.filter(
    (a) =>
      inPath(a, b.path) &&
      (!b.sprint || (b.sprint === "-" ? !a.sprint : a.sprint === b.sprint.slice(1))) &&
      (!b.risk || a.risk === b.risk) &&
      (!b.kind || a.kind === b.kind) &&
      (!b.state || a.lane === b.state) &&
      (!b.project || scope(a.t) === b.project) &&
      (!q || taskMatch(a.t, q) || a.text.includes(q)),
  );
}
function boardLanes(list) {
  const by = u.board.by;
  const value = (a) => (by === "workflow" ? a.lane : a[by]);
  const buckets = groupTickets(list, value);
  const keys = {
    kind: ticketTypes,
    workflow,
    risk: [...ticketRisks].reverse(),
    epic: uniq(s.tickets.map(value)),
    sprint: uniq(["", ...s.tickets.map(value)]),
  }[by];
  return keys
    .filter((k) => by !== "epic" || buckets.has(k))
    .map((k) => ({
      key: k,
      name:
        by === "sprint"
          ? k || "Backlog"
          : by === "kind"
            ? { Task: "Tasks", Chore: "Chores", Testing: "Testing" }[k]
            : k,
      tickets: buckets.get(k) || [],
    }));
}
