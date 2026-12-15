// Build the public Bufferx landing page and Sites deploy files from site/src and board/board.json.
// Usage: bun tools/build-site.js          write site/dist
//        bun tools/build-site.js --check  fail if site/dist is stale
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";

const root = process.cwd();
const check = process.argv.includes("--check");
const board = JSON.parse(await readFile(join(root, "board/board.json"), "utf8"));
const tasks = board.tasks;
const required = tasks.filter((t) => !t.optional);
const done = required.filter((t) => t.status === "done");
const daysDone = done.reduce((a, t) => a + Number(t.days || 0), 0);
const daysLeft = required.filter((t) => t.status !== "done").reduce((a, t) => a + Number(t.days || 0), 0);
const pct = required.length ? Math.round((done.length / required.length) * 1000) / 10 : 0;

function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}
function fmt(n) {
  n = Number(n || 0);
  return Math.abs(n - Math.round(n)) < 0.001 ? String(Math.round(n)) : n.toFixed(1);
}

const milestones = [];
for (const m of board.milestones) {
  const msTasks = required.filter((t) => t.ms === m.id);
  if (!msTasks.length) continue;
  const msDone = msTasks.filter((t) => t.status === "done");
  const totalDays = msTasks.reduce((a, t) => a + Number(t.days || 0), 0);
  const doneDays = msDone.reduce((a, t) => a + Number(t.days || 0), 0);
  const leftDays = totalDays - doneDays;
  const mPct = totalDays > 0 ? Math.round((doneDays / totalDays) * 100) : 0;
  milestones.push({
    id: m.id,
    name: m.name,
    doneTasks: msDone.length,
    totalTasks: msTasks.length,
    leftDays,
    mPct: Math.max(0, Math.min(100, mPct)),
    complete: msTasks.length > 0 && msDone.length === msTasks.length,
  });
}
const msDoneCount = milestones.filter((m) => m.complete).length;
const roadmapHtml = milestones
  .map(
    (m) =>
      `<article class="ms" data-ms="${esc(m.id)}">` +
      `<div class="ms-top"><b>${esc(m.id)}</b><span>${m.doneTasks}/${m.totalTasks} tasks</span></div>` +
      `<div class="ms-name">${esc(m.name)}</div>` +
      `<div class="ms-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${m.mPct}" aria-label="${esc(m.name)} progress"><i style="width:${m.mPct}%"></i></div>` +
      `<div class="ms-foot"><span>${esc(fmt(m.leftDays))} d left</span><span>${m.mPct}%</span></div>` +
      `</article>`
  )
  .join("");

let html = await readFile(join(root, "site/src/index.html"), "utf8");
const replacements = {
  "{{TASKS_DONE}}": String(done.length),
  "{{TASKS_TOTAL}}": String(required.length),
  "{{PERCENT_DONE}}": String(pct),
  "{{DAYS_DONE}}": esc(fmt(daysDone)),
  "{{DAYS_LEFT}}": esc(fmt(daysLeft)),
  "{{MILESTONE_DONE}}": String(msDoneCount),
  "{{MILESTONE_TOTAL}}": String(milestones.length),
  "{{UPDATED}}": esc(board.updated),
  "{{ROADMAP}}": roadmapHtml,
};
for (const [key, value] of Object.entries(replacements)) {
  html = html.split(key).join(value);
}
// Add the favicon link once.
html = html.replace(
  '<meta name="description"',
  '<link rel="icon" href="/favicon.svg" type="image/svg+xml">\n<meta name="description"'
);

const worker = `// Bufferx static site worker: serve assets and add small security headers.
export default {
  async fetch(request, env) {
    const res = await env.ASSETS.fetch(request);
    const out = new Response(res.body, res);
    out.headers.set("X-Content-Type-Options", "nosniff");
    out.headers.set("X-Frame-Options", "DENY");
    out.headers.set("Referrer-Policy", "no-referrer");
    return out;
  },
};
`;
const manifest = {
  entrypoint: "worker.js",
  compatibilityDate: "2026-12-15",
  compatibilityFlags: [],
  modules: [{ name: "worker.js", type: "esm", path: "worker.js" }],
  assetsDirectory: "assets",
  spa: false,
};
const favicon = await readFile(join(root, "site/src/favicon.svg"), "utf8");
const robots = "User-agent: *\nAllow: /\n";

const outputs = {
  "site/dist/assets/index.html": html,
  "site/dist/assets/favicon.svg": favicon,
  "site/dist/assets/robots.txt": robots,
  "site/dist/worker.js": worker,
  "site/dist/manifest.json": JSON.stringify(manifest, null, 2) + "\n",
};

let stale = [];
for (const [rel, content] of Object.entries(outputs)) {
  const full = join(root, rel);
  if (check) {
    let old = "";
    try {
      old = await readFile(full, "utf8");
    } catch {}
    if (old !== content) stale.push(rel);
  } else {
    await mkdir(dirname(full), { recursive: true });
    await writeFile(full, content);
  }
}
if (check) {
  if (stale.length) {
    console.error("site_build_stale:", stale.join(", "));
    console.error("run: bun tools/build-site.js");
    process.exit(1);
  }
  console.log("site_build_check_ok", Object.keys(outputs).length, "files");
} else {
  console.log("site_build_ok", Object.keys(outputs).length, "files", "tasks", done.length + "/" + required.length);
}
