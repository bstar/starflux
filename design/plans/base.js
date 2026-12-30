const $ = (s) => document.querySelector(s),
  $$ = (s) => [...document.querySelectorAll(s)];
const app = $("#app"),
  modal = $("#dlg"),
  note = $("#toast"),
  esc = (v) =>
    String(v ?? "").replace(
      /[&<>"']/g,
      (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" })[c],
    );
const paths = {
  overview: "M3 3h7v9H3z M14 3h7v5h-7z M3 16h7v5H3z M14 12h7v9h-7z",
  activity: "M2 12h5l3-8 4 16 3-8h5",
  play: "m7 5 12 7-12 7Z",
  pause: "M8 5v14m8-14v14",
  board: "M3 4h18v16H3z M9 4v16 M15 4v16 M3 9h6 M9 12h6 M15 8h6",
  epic: "M14 2 4 14h7l-1 8 10-13h-7z",
  feature: "m12 3 9 5-9 5-9-5z M3 12l9 5 9-5 M3 16l9 5 9-5",
  story: "M6 3h12v18l-6-4-6 4z",
  chore: "m14 6 4 4 3-3a6 6 0 0 1-7 7L7 21l-4-4 7-7a6 6 0 0 1 7-7z",
  testing: "M8 3h8 M10 3v6l-6 10q-1 2 2 2h12q3 0 2-2L14 9V3 M7 14h10",
  ticket: "M4 4h16v16H4z M8 12l3 3 5-6",
  risk: "M4 19v-3 M9 19v-7 M14 19V8 M19 19V4",
  agents: "M3 6h18v13H3z M8 12h.1 M16 12h.1 M9 16h6 M12 6V3 M1 11v4m22-4v4",
  tasks: "M9 6h12M9 12h12M9 18h12M2 5l1.5 1.5L6 4 M2 11l1.5 1.5L6 10M2 17l1.5 1.5L6 16",
  map: "M4 3h6v5H4z M14 16h6v5h-6z M4 16h6v5H4z M7 8v8m0-4h10v4",
  inbox: "m3 13 3-9h12l3 9v7H3z M3 13h5l2 3h4l2-3h5",
  analysis: "M3 20V4m0 16h18 M8 16v-5 M13 16V6 M18 16V9",
  plan: "M5 3h10l4 4v14H5z M14 3v5h5 M9 12h6 M9 16h6",
  flag: "M5 21V3m0 1h14l-3 5 3 5H5",
  desktop: "M3 4h18v13H3z M8 21h8m-4-4v4",
  right: "m9 6 6 6-6 6",
  down: "m6 9 6 6 6-6",
  left: "m15 6-6 6 6 6",
  arrow: "M4 12h16m-6-6 6 6-6 6",
  send: "M12 20V4m-7 7 7-7 7 7",
  check: "m4 12 5 5L20 6",
  copy: "M9 9h12v12H9z M15 6V3H3v12h3",
  cross: "M6 6l12 12M18 6 6 18",
  theme: "M12 3a9 9 0 1 1 0 18 9 9 0 1 1 0-18 M12 3v18M15 4v16M18 6v12",
  plus: "M12 5v14M5 12h14",
  swap: "m8 8 4-4 4 4m-8 8 4 4 4-4",
  search: "M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0m-2 5 6 6",
  settings: "M3 7h6m4 0h8M3 17h10m4 0h4M9 4h4v6H9zM13 14h4v6h-4z",
  open: "M13 4h7v7m0-7L10 14m-1-9H4v15h15v-5",
  box: "m12 3 9 4.5v9L12 21l-9-4.5v-9Zm-9 4.5 9 4.5 9-4.5m-9 4.5v9",
  folder: "M3 5h7l2 2h9v12H3z",
  history: "M3 10a9 9 0 1 1 1 7M3 4v6h6 M12 7v5l3 2",
  shield: "M12 2 3 6v6q1 7 9 10 8-3 9-10V6z M8 12l3 3 5-6",
  bell: "M4 17h16l-2-4V9a6 6 0 1 0-12 0v4z M10 20h4",
  question: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M9 9a3 3 0 1 1 5 2l-2 2v1m0 3h.1",
  info: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 8h.1M12 11v5",
  proof: "M6 5H4v16h16V5h-2M9 3h6v4H9z M8 14l3 3 5-6",
  terminal: "M3 4h18v16H3z M7 9l3 3-3 3m6 0h4",
  clock: "M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 7v5l3 2",
  lock: "M5 10h14v11H5zM8 10V7a4 4 0 1 1 8 0v3M12 14v3",
  warning: "m12 3 10 17H2ZM12 9v4m0 3h.1",
  talk: "M4 4h16v13H9l-5 4z M8 9h8M8 13h5",
  menu: "M3 6h18M3 12h18M3 18h18",
  layers: "M2 8l10-5 10 5-10 5Zm0 5 10 5 10-5M2 17l10 5 10-5",
  refresh: "M20 10a8 8 0 1 0 0 5M20 4v6h-6",
  branch:
    "M5 5a2 2 0 1 1 4 0 2 2 0 1 1-4 0M5 19a2 2 0 1 1 4 0 2 2 0 1 1-4 0M7 7v10m0-2Q7 10 15 10V7M13 5a2 2 0 1 1 4 0 2 2 0 1 1-4 0",
  eye: "M2 12q10-16 20 0-10 16-20 0 M9 12a3 3 0 1 1 6 0 3 3 0 1 1-6 0",
  signal: "M3 9q9-8 18 0M6 13q6-6 12 0m-9 4q3-3 6 0m-3 3h.1",
  book: "M3 5q4-3 9 0 5-3 9 0v15q-4-3-9 0-5-3-9 0zM12 5v15",
};
const icon = (name, size = 16) =>
  `<svg class="ico" width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" aria-hidden="true" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round"><path d="${paths[name] || paths.box}"/></svg>`;
const brand = `<div class="brand"><svg aria-hidden="true" width="26" height="26" viewBox="-.5 .5 24 24"><path fill="#40eee0" d="M0 9L7 2H23L18 7H9L7 9Z"/><path fill="#9152dc" d="M0 16L7 9H20L15 14H9L7 16Z"/><path fill="#ff7a1a" d="M0 23L7 16H14L7 23Z"/></svg>star<span>/</span>FLUX</div>`;
const attr = (op, key = "") => `data-op="${esc(op)}" data-key="${esc(key)}"`;
const btn = (label, op, key = "", cl = "btn", sym = "", disabled = false) =>
  `<button class="${cl}" ${attr(op, key)} ${disabled ? "disabled" : ""}>${sym ? icon(sym) : ""}${esc(label)}</button>`;
const ib = (name, label, op, key = "", cl = "iconbtn") =>
  `<button type="button" class="${cl}" ${attr(op, key)} aria-label="${esc(label)}" title="${esc(label)}">${icon(name, 17)}</button>`;
const badge = (s, text = s) => `<span class="badge ${tone(s)}"><span class="dot"></span>${esc(text)}</span>`;
const pill = (s) => `<span class="pill">${esc(s)}</span>`;
const tone = (s) =>
  ({
    Working: "mint",
    Active: "mint",
    Done: "done",
    Ready: "blue",
    Proposed: "muted",
    Planned: "muted",
    Review: "violet",
    Blocked: "orange",
    "Needs input": "orange",
    "On hold": "orange",
    Paused: "orange",
    Ended: "muted",
    Passed: "mint",
    Failed: "red",
    Pending: "orange",
    Critical: "red",
    High: "orange",
    Medium: "blue",
    Open: "blue",
    Offline: "red",
    Resolved: "mint",
    Stopped: "muted",
  })[s] || "muted";
const count = (n, what, plural = what + "s") => `${n} ${n === 1 ? what : plural}`;
const blank = (name, msg, sym = "inbox") =>
  `<div class="empty">${icon(sym, 24)}<b>${esc(name)}</b><p>${esc(msg)}</p></div>`;
const box = (txt, type = "note", sym = "info") =>
  `<div class="callout ${type}">${icon(sym, 17)}<span>${esc(txt)}</span></div>`;
const searchField = (name, value, hint) =>
  `<div class="searchfield">${icon("search", 16)}<input id="${name}" value="${esc(value)}" type="search" autocomplete="off" aria-label="${esc(hint)}" placeholder="${esc(hint)}"></div>`;
const label = (s) => `<div class="label">${esc(s)}</div>`;
const uniq = (a) => Array.from(new Set(a));
const scope = (t) => t.project || "Whole folder";
const sameArea = (a, b) => !a || !b || a === b || a.startsWith(b + "/") || b.startsWith(a + "/");
let timer = 0;
function toast(str) {
  note.textContent = str;
  note.hidden = false;
  clearTimeout(timer);
  timer = setTimeout(() => (note.hidden = true), 4500);
}
