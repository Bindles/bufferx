// Build the public Bufferx landing page and Sites deploy files from site/src.
// Stats and roadmap come from site/src/board-summary.json, written by fbx-board.
// Usage: bun tools/build-site.js          write site/dist
//        bun tools/build-site.js --check  fail if site/dist is stale
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { dirname, join } from "node:path";

const root = process.cwd();
const check = process.argv.includes("--check");
const summary = JSON.parse(await readFile(join(root, "site/src/board-summary.json"), "utf8"));

function esc(s) {
  return String(s == null ? "" : s).replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
}
function fmt(n) {
  n = Number(n || 0);
  return Math.abs(n - Math.round(n)) < 0.001 ? String(Math.round(n)) : n.toFixed(1);
}

const milestones = Array.isArray(summary.milestones) ? summary.milestones : [];
const roadmapHtml = milestones
  .map((m) => {
    const pct = Math.max(0, Math.min(100, Math.round(Number(m.percent || 0))));
    return (
      `<article class="ms" data-ms="${esc(m.id)}">` +
      `<div class="ms-top"><b>${esc(m.id)}</b><span>${Number(m.tasks_done) || 0}/${Number(m.tasks) || 0} tasks</span></div>` +
      `<div class="ms-name">${esc(m.name)}</div>` +
      `<div class="ms-bar" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow="${pct}" aria-label="${esc(m.name)} progress"><i style="width:${pct}%"></i></div>` +
      `<div class="ms-foot"><span>${esc(fmt(m.days_remaining))} d left</span><span>${pct}%</span></div>` +
      `</article>`
    );
  })
  .join("");

let html = await readFile(join(root, "site/src/index.html"), "utf8");
const replacements = {
  "{{TASKS_DONE}}": String(summary.tasks_done),
  "{{TASKS_TOTAL}}": String(summary.tasks_total),
  "{{PERCENT_DONE}}": esc(fmt(summary.percent_tasks_done)),
  "{{DAYS_DONE}}": esc(fmt(summary.days_done)),
  "{{DAYS_LEFT}}": esc(fmt(summary.days_remaining)),
  "{{MILESTONE_DONE}}": String(summary.milestones_done),
  "{{MILESTONE_TOTAL}}": String(summary.milestones_total),
  "{{UPDATED}}": esc(summary.updated),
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

const stale = [];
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
  console.log(
    "site_build_ok",
    Object.keys(outputs).length,
    "files",
    "tasks",
    summary.tasks_done + "/" + summary.tasks_total
  );
}
