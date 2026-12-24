// T175 safe soak harness.
//
// Runs an isolated Bufferx panel in a temp folder and exercises the job queue
// and state refresh. It never starts Freebuff, never signs in, and never uses
// real profiles or the real %APPDATA%\fbx data. Jobs are harmless echo commands
// only, with no project root and no send-files.
//
// Usage:
//   bun tools/soak.js                         # full T175 target: 8 h, 100 jobs, 4 profiles
//   bun tools/soak.js --seconds 45 --jobs 100 # short run with bursts and failure probes
//   bun tools/soak.js --hours 8 --jobs 100 --profiles 4 --json
//
// The full 8 h run is the T175 proof. A shorter run only checks the harness
// and gives a sample; it does not prove the 8 h requirement.

import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readdir, readFile, rm, stat } from "node:fs/promises";
import { tmpdir } from "node:os";
import { isAbsolute, join, relative, resolve } from "node:path";
import net from "node:net";

const USAGE = `T175 safe soak harness

Usage: bun tools/soak.js [options]

Defaults match T175: 8 hours, 100 echo jobs in 10-job bursts, 4 profiles,
plus 2 cancel probes and 1 timeout probe.

Options:
  --hours N                run for N hours (default 8)
  --minutes N              run for N minutes (overrides default hours)
  --seconds N              run for N seconds (overrides minutes/hours)
  --jobs N                 number of echo jobs (default 100)
  --burst-size N           echo jobs submitted together per burst (default 10)
  --cancel-jobs N          queued probe jobs to cancel (default 2)
  --timeout-jobs N         probe jobs that must time out after 5 s (default 1)
  --profiles N             number of dummy profiles (default 4)
  --max-state-ms N         state refresh limit per sample (default 100)
  --max-mem-growth-mb N    allowed panel working-set growth (default 32)
  --max-disk-growth-mb N   allowed temp data growth (default 8)
  --max-state-file-mb N    allowed coordinator.json size (default 2)
  --bin PATH               path to fbx binary (default target/release/fbx)
  --json                   print only the JSON summary
  --keep                   keep the temp folder (prints its path)
  --help                   show this help

Safety: the panel gets its own temp APPDATA/config, FBX_PROFILES and loopback
port. It creates dummy unsigned profiles and runs only harmless echo jobs,
queued cancel probes and short sleep timeout probes. It does not open Freebuff,
sign in, read real profiles, or print the token.`;

function parseArgs(argv) {
  const opts = {
    newDurationMs: null,
    jobs: 100,
    burstSize: 10,
    cancelJobs: 2,
    timeoutJobs: 1,
    profiles: 4,
    maxStateMs: 100,
    maxMemGrowthMb: 32,
    maxDiskGrowthMb: 8,
    maxStateFileMb: 2,
    bin: process.env.FBX_BIN || "",
    json: false,
    keep: false,
    help: false,
  };
  const need = (i, name) => {
    if (i + 1 >= argv.length) throw new Error(`${name} needs a value`);
    return argv[++i];
  };
  const num = (value, name, min, max) => {
    const n = Number(value);
    if (!Number.isFinite(n) || n < min || n > max) {
      throw new Error(`${name} must be a number from ${min} to ${max}`);
    }
    return n;
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--help" || a === "-h") opts.help = true;
    else if (a === "--json") opts.json = true;
    else if (a === "--keep") opts.keep = true;
    else if (a === "--hours") opts.newDurationMs = num(need(i++, a), a, 0.001, 48) * 3600 * 1000;
    else if (a === "--minutes") opts.newDurationMs = num(need(i++, a), a, 0.01, 2880) * 60 * 1000;
    else if (a === "--seconds") opts.newDurationMs = num(need(i++, a), a, 0.5, 172800) * 1000;
    else if (a === "--jobs") opts.jobs = Math.round(num(need(i++, a), a, 1, 100000));
    else if (a === "--burst-size") opts.burstSize = Math.round(num(need(i++, a), a, 1, 1000));
    else if (a === "--cancel-jobs") opts.cancelJobs = Math.round(num(need(i++, a), a, 0, 1000));
    else if (a === "--timeout-jobs") opts.timeoutJobs = Math.round(num(need(i++, a), a, 0, 100));
    else if (a === "--profiles") opts.profiles = Math.round(num(need(i++, a), a, 1, 8));
    else if (a === "--max-state-ms") opts.maxStateMs = num(need(i++, a), a, 1, 60000);
    else if (a === "--max-mem-growth-mb") opts.maxMemGrowthMb = num(need(i++, a), a, 0, 100000);
    else if (a === "--max-disk-growth-mb") opts.maxDiskGrowthMb = num(need(i++, a), a, 0, 100000);
    else if (a === "--max-state-file-mb") opts.maxStateFileMb = num(need(i++, a), a, 0, 1000);
    else if (a === "--bin") opts.bin = need(i++, a);
    else throw new Error(`unknown argument: ${a}`);
  }
  opts.durationMs = opts.newDurationMs ?? 8 * 3600 * 1000;
  return opts;
}

let opts;
try {
  opts = parseArgs(process.argv.slice(2));
} catch (e) {
  console.error(`soak: ${e.message}`);
  console.error(USAGE);
  process.exit(2);
}
if (opts.help) {
  console.log(USAGE);
  process.exit(0);
}

const sleep = (ms) => new Promise((r) => setTimeout(r, Math.max(0, ms)));
const round = (n, d = 2) => (typeof n === "number" && Number.isFinite(n) ? Number(n.toFixed(d)) : null);
const clamp = (n, lo, hi) => Math.max(lo, Math.min(hi, n));
const PROBE_TIMEOUT_SECS = 5;
const fullT175Target =
  opts.durationMs === 8 * 3600 * 1000 && opts.jobs === 100 && opts.profiles === 4;

function sleepCommand(seconds) {
  return process.platform === "win32"
    ? `ping -n ${seconds + 1} 127.0.0.1 >nul`
    : `sleep ${seconds}`;
}

function isInside(parent, child) {
  const rel = relative(resolve(parent), resolve(child));
  return rel !== "" && !rel.startsWith("..") && !isAbsolute(rel);
}

async function freePort() {
  return await new Promise((resolvePort, reject) => {
    const srv = net.createServer();
    srv.unref();
    srv.on("error", reject);
    srv.listen(0, "127.0.0.1", () => {
      const port = srv.address().port;
      srv.close(() => resolvePort(port));
    });
  });
}

async function fileSize(path) {
  try {
    return (await stat(path)).size;
  } catch {
    return 0;
  }
}

async function dirStats(root) {
  let bytes = 0;
  let files = 0;
  async function walk(dir) {
    let entries;
    try {
      entries = await readdir(dir, { withFileTypes: true });
    } catch {
      return;
    }
    for (const e of entries) {
      const full = join(dir, e.name);
      if (e.isDirectory()) await walk(full);
      else if (e.isFile()) {
        files++;
        try {
          bytes += (await stat(full)).size;
        } catch {}
      }
    }
  }
  await walk(root);
  return { bytes, files };
}

async function readRssMb(pid) {
  if (process.platform === "win32") {
    const p = Bun.spawn(
      [
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-Command",
        `(Get-Process -Id ${pid} -ErrorAction Stop).WorkingSet64`,
      ],
      { stdout: "pipe", stderr: "ignore" }
    );
    const out = await new Response(p.stdout).text();
    const code = await p.exited;
    if (code !== 0) return null;
    const n = Number(out.trim());
    return Number.isFinite(n) && n > 0 ? round(n / 1048576, 2) : null;
  }
  if (process.platform === "linux") {
    try {
      const s = await readFile(`/proc/${pid}/status`, "utf8");
      const m = s.match(/^VmRSS:\s+(\d+)\s+kB/m);
      return m ? round(Number(m[1]) / 1024, 2) : null;
    } catch {
      return null;
    }
  }
  try {
    const p = Bun.spawn(["ps", "-o", "rss=", "-p", String(pid)], {
      stdout: "pipe",
      stderr: "ignore",
    });
    const out = await new Response(p.stdout).text();
    await p.exited;
    const kb = Number(out.trim());
    return Number.isFinite(kb) && kb > 0 ? round(kb / 1024, 2) : null;
  } catch {
    return null;
  }
}

function stats(values) {
  const clean = values.filter((v) => typeof v === "number" && Number.isFinite(v)).sort((a, b) => a - b);
  if (!clean.length) return { count: 0, min: null, p50: null, p95: null, max: null, avg: null };
  const pct = (p) => clean[Math.min(clean.length - 1, Math.max(0, Math.ceil(p * clean.length) - 1))];
  const sum = clean.reduce((a, b) => a + b, 0);
  return {
    count: clean.length,
    min: round(clean[0]),
    p50: round(pct(0.5)),
    p95: round(pct(0.95)),
    max: round(clean[clean.length - 1]),
    avg: round(sum / clean.length),
  };
}

const cwd = process.cwd();
const bin = opts.bin
  ? resolve(cwd, opts.bin)
  : resolve(cwd, "target", "release", process.platform === "win32" ? "fbx.exe" : "fbx");
if (!existsSync(bin)) {
  console.error(`soak: fbx binary not found: ${bin}`);
  console.error("Build it first: cargo build --release");
  process.exit(1);
}

const workDir = await mkdtemp(join(tmpdir(), "fbx-soak-"));
const appData = join(workDir, "appdata");
const configHome = join(workDir, "config");
const profilesDir = join(workDir, "profiles");
const homeDir = join(workDir, "home");
for (const d of [appData, configHome, profilesDir, homeDir]) await mkdir(d, { recursive: true });
const configDir = process.platform === "win32" ? join(appData, "fbx") : join(configHome, "fbx");
const childEnv = {
  ...process.env,
  FBX_PROFILES: profilesDir,
  FBX_NO_OPEN: "1",
  APPDATA: appData,
  XDG_CONFIG_HOME: configHome,
};
if (process.platform !== "win32") childEnv.HOME = homeDir;

const tokenBytes = new Uint8Array(24);
crypto.getRandomValues(tokenBytes);
const token = [...tokenBytes].map((b) => b.toString(16).padStart(2, "0")).join("");
const port = await freePort();
const base = `http://127.0.0.1:${port}`;

let panel = null;
let cleaning = null;

async function stopPanel() {
  if (!panel) return;
  if (panel.exitCode === null) {
    try {
      panel.kill();
    } catch {}
    const stopped = await Promise.race([
      panel.exited.then(() => true),
      sleep(2000).then(() => false),
    ]);
    if (!stopped && panel.pid) {
      if (process.platform === "win32") {
        Bun.spawnSync(["taskkill", "/PID", String(panel.pid), "/T", "/F"], {
          stdout: "ignore",
          stderr: "ignore",
        });
      } else {
        try {
          process.kill(panel.pid, "SIGKILL");
        } catch {}
      }
      await Promise.race([panel.exited, sleep(1000)]);
    }
  }
}

async function cleanup() {
  if (cleaning) return cleaning;
  cleaning = (async () => {
    await stopPanel();
    if (!opts.keep) {
      await rm(workDir, { recursive: true, force: true }).catch(() => {});
    }
  })();
  return cleaning;
}

for (const sig of ["SIGINT", "SIGTERM"]) {
  process.on(sig, async () => {
    if (!opts.json) console.error(`soak: stopped by ${sig}`);
    await cleanup();
    process.exit(130);
  });
}

let exitCode = 1;
try {
  if (!opts.json) {
    console.log("soak_test: T175 safe harness");
    console.log(`soak: isolated temp data: ${workDir}`);
    console.log(
      `soak: ${opts.profiles} dummy profiles, ${opts.jobs} echo jobs in ${opts.burstSize}-job bursts over ${round(opts.durationMs / 1000, 1)} s, ${opts.cancelJobs} cancel probes, ${opts.timeoutJobs} timeout probes`
    );
    console.log("soak: no sign-in, no Freebuff start, loopback panel only");
  }

  panel = Bun.spawn([bin, "panel", "--port", String(port), "--token", token, "--quiet"], {
    env: childEnv,
    stdout: "ignore",
    stderr: "ignore",
  });

  // Wait for the isolated panel to answer /hello.
  {
    const deadline = Date.now() + 15000;
    let ready = false;
    while (Date.now() < deadline) {
      if (panel.exitCode !== null) {
        throw new Error(`panel exited early with code ${panel.exitCode}`);
      }
      try {
        const res = await fetch(`${base}/hello`, { signal: AbortSignal.timeout(1000) });
        if (res.ok) {
          const hello = await res.json();
          if (hello && hello.app === "bufferx") {
            ready = true;
            break;
          }
        }
      } catch {}
      await sleep(100);
    }
    if (!ready) throw new Error("panel did not answer /hello within 15 s");
  }

  async function apiJson(method, path, body) {
    const headers = { "X-FBX-Token": token };
    const init = { method, headers, signal: AbortSignal.timeout(15000) };
    if (body !== undefined) {
      headers["Content-Type"] = "application/json";
      init.body = JSON.stringify(body);
    }
    const res = await fetch(base + path, init);
    const text = await res.text();
    let data;
    try {
      data = JSON.parse(text);
    } catch {
      data = { error: text.slice(0, 300) };
    }
    if (!res.ok || data.ok !== true) {
      throw new Error(`${method} ${path} failed (${res.status}): ${data.error || "request failed"}`);
    }
    return data;
  }

  const stateLatencies = [];
  let maxQueueDepth = 0;
  async function getState(record) {
    const t0 = performance.now();
    const res = await fetch(base + "/api/state", {
      headers: { "X-FBX-Token": token },
      signal: AbortSignal.timeout(10000),
    });
    const text = await res.text();
    const ms = performance.now() - t0;
    let data;
    try {
      data = JSON.parse(text);
    } catch {
      throw new Error(`state returned bad JSON (${res.status})`);
    }
    if (!res.ok || data.ok !== true) {
      throw new Error(`GET /api/state failed (${res.status}): ${data.error || "request failed"}`);
    }
    const queuedNow = Number(data.queue && data.queue.queued);
    if (Number.isFinite(queuedNow) && queuedNow > maxQueueDepth) maxQueueDepth = queuedNow;
    if (record) stateLatencies.push(ms);
    return { ms, data };
  }

  // The token gate must stay on.
  const unauth = await fetch(`${base}/api/state`, { signal: AbortSignal.timeout(5000) });
  const tokenGateOk = unauth.status === 401;

  // Create only dummy profiles in the isolated profile folder.
  for (let i = 1; i <= opts.profiles; i++) {
    await apiJson("POST", "/api/profile/add", {
      id: `soak${i}`,
      label: `Soak ${i}`,
      note: "T175 safe soak dummy profile. Never signed in.",
    });
  }

  // Warm up the state path, then check isolation before any job runs.
  for (let i = 0; i < 3; i++) await getState(false);
  const initial = (await getState(false)).data;
  const expectedIds = Array.from({ length: opts.profiles }, (_, i) => `soak${i + 1}`);
  const profileDirsIsolated = (initial.profiles || []).every(
    (p) => typeof p.dir === "string" && isInside(workDir, p.dir)
  );
  const profilesOk =
    (initial.profiles || []).length === opts.profiles &&
    expectedIds.every((id) => (initial.profiles || []).some((p) => p.id === id));
  const signedInZero =
    initial.signed_in_count === 0 &&
    (initial.profiles || []).every((p) => p.signed_in === false);
  const notRunning = (initial.profiles || []).every((p) => p.running === false);
  const stateFile = join(configDir, "coordinator.json");
  const metricsFile = join(configDir, "metrics.jsonl");
  const auditFile = join(configDir, "audit.jsonl");
  const isolationOk =
    profileDirsIsolated && signedInZero && notRunning && existsSync(stateFile) && existsSync(profilesDir);
  if (!tokenGateOk) throw new Error("token gate failed: /api/state did not return 401 without a token");
  if (!isolationOk) throw new Error("isolation check failed: temp data or dummy profiles are not isolated");
  if (!profilesOk || !signedInZero || !notRunning) {
    throw new Error("dummy profile setup failed: expected stopped, unsigned temp profiles only");
  }

  const metricsStart = await fileSize(metricsFile);
  const auditStart = await fileSize(auditFile);
  const diskStart = await dirStats(workDir);
  const memoryStartMb = await readRssMb(panel.pid);

  const soakStart = Date.now();
  const resourceIntervalMs = clamp(Math.floor(opts.durationMs / 12), 1000, 300000);
  const idleStateIntervalMs = clamp(Math.floor(opts.durationMs / 120), 500, 10000);
  let lastResourceAt = 0;
  const resourceSamples = [
    {
      at_s: 0,
      mem_mb: memoryStartMb,
      disk_bytes: diskStart.bytes,
      files: diskStart.files,
      state_bytes: await fileSize(stateFile),
      metrics_bytes: metricsStart,
      audit_bytes: auditStart,
    },
  ];

  async function maybeSampleResources(force = false) {
    const now = Date.now();
    if (!force && now - lastResourceAt < resourceIntervalMs) return;
    lastResourceAt = now;
    const [mem, disk] = await Promise.all([readRssMb(panel.pid), dirStats(workDir)]);
    resourceSamples.push({
      at_s: round((now - soakStart) / 1000, 1),
      mem_mb: mem,
      disk_bytes: disk.bytes,
      files: disk.files,
      state_bytes: await fileSize(stateFile),
      metrics_bytes: await fileSize(metricsFile),
      audit_bytes: await fileSize(auditFile),
    });
  }

  async function idleUntil(target) {
    while (Date.now() < target) {
      const left = target - Date.now();
      if (left <= 0) return;
      await sleep(Math.min(left, idleStateIntervalMs));
      if (Date.now() < target) {
        await getState(true);
        await maybeSampleResources();
      }
    }
  }

  let submitted = 0;
  let echoSubmitted = 0;
  let cancelSubmitted = 0;
  let timeoutSubmitted = 0;
  let done = 0;
  let canceled = 0;
  let timedOut = 0;
  let failed = 0;
  let badOutput = 0;
  let stuck = 0;
  let retries = 0;
  let cancelPreconditionOk = 0;
  let cancelRequestsOk = 0;
  let cancelVerified = 0;
  const failures = [];
  const totalJobs = opts.jobs + opts.cancelJobs + opts.timeoutJobs;

  async function submitJob(kind, spec, extra = {}) {
    try {
      const queued = await apiJson("POST", "/api/jobs", spec);
      submitted++;
      if (kind === "echo") echoSubmitted++;
      else if (kind === "cancel") cancelSubmitted++;
      else if (kind === "timeout") timeoutSubmitted++;
      return { ok: true, id: queued.id, kind, ...extra };
    } catch (e) {
      failed++;
      failures.push({ job: spec.title, kind, error: e.message });
      return { ok: false, kind, error: e.message };
    }
  }

  const terminalStatuses = new Set(["done", "failed", "canceled"]);
  async function waitForJobs(active, waitMs) {
    const deadline = Date.now() + waitMs;
    let snapshot = new Map();
    while (Date.now() < deadline) {
      const { data } = await getState(true);
      snapshot = new Map((data.jobs || []).map((j) => [j.id, j]));
      if (
        active.every((item) => {
          const job = snapshot.get(item.id);
          return job && terminalStatuses.has(job.status);
        })
      ) {
        return snapshot;
      }
      await sleep(40);
    }
    return snapshot;
  }

  const burstCount = Math.ceil(opts.jobs / opts.burstSize);
  const timeoutCommandLine = sleepCommand(PROBE_TIMEOUT_SECS + 1);

  for (let b = 0; b < burstCount; b++) {
    const due = soakStart + (b * opts.durationMs) / burstCount;
    await idleUntil(due);
    const active = [];

    // Timeout probes run first in the first burst. They also keep the worker
    // busy while the first burst and its cancel probes queue up.
    if (b === 0 && opts.timeoutJobs > 0) {
      const timeoutSpecs = Array.from({ length: opts.timeoutJobs }, (_, k) => ({
        title: `soak timeout ${k + 1}/${opts.timeoutJobs}`,
        command: timeoutCommandLine,
        target: "auto",
        timeout_secs: PROBE_TIMEOUT_SECS,
        confirm_human: true,
      }));
      const results = await Promise.all(
        timeoutSpecs.map((spec) => submitJob("timeout", spec, { timeout_secs: PROBE_TIMEOUT_SECS }))
      );
      for (const r of results) if (r.ok) active.push(r);
    }

    const first = b * opts.burstSize + 1;
    const last = Math.min(opts.jobs, (b + 1) * opts.burstSize);
    const echoSpecs = [];
    for (let i = first; i <= last; i++) {
      const marker = `soak-${i}-ok`;
      echoSpecs.push({
        index: i,
        marker,
        spec: {
          title: `soak ${i}/${opts.jobs}`,
          command: `echo ${marker}`,
          target: "auto",
          timeout_secs: 15,
          confirm_human: true,
        },
      });
    }
    const echoResults = await Promise.all(
      echoSpecs.map((e) => submitJob("echo", e.spec, { index: e.index, marker: e.marker }))
    );
    for (const r of echoResults) if (r.ok) active.push(r);

    // Cancel probes stay queued behind a hold tag until the cancel path removes them.
    if (b === 0 && opts.cancelJobs > 0) {
      const cancelSpecs = Array.from({ length: opts.cancelJobs }, (_, k) => ({
        title: `soak cancel ${k + 1}/${opts.cancelJobs}`,
        command: `echo soak-cancel-${k + 1}-must-not-run`,
        target: "auto",
        require: ["soak-cancel-hold"],
        timeout_secs: 15,
        confirm_human: true,
      }));
      const results = await Promise.all(
        cancelSpecs.map((spec, k) => submitJob("cancel", spec, { index: k + 1 }))
      );
      const cancelActive = results.filter((r) => r.ok);
      if (cancelActive.length) {
        const pre = (await getState(true)).data;
        for (const item of cancelActive) {
          const job = (pre.jobs || []).find((j) => j.id === item.id);
          if (job && job.status === "queued" && job.attempts === 0) {
            cancelPreconditionOk++;
          } else {
            failures.push({
              job: item.id,
              kind: "cancel",
              error: "cancel probe was not queued",
              last_status: job ? job.status : "missing",
            });
          }
        }
        const cancelRequested = [];
        for (const item of cancelActive) {
          try {
            await apiJson("POST", "/api/jobs/cancel", { id: item.id });
            cancelRequestsOk++;
            cancelRequested.push(item);
          } catch (e) {
            failed++;
            failures.push({ job: item.id, kind: "cancel", error: e.message });
          }
        }
        if (cancelRequested.length) {
          const post = (await getState(true)).data;
          for (const item of cancelRequested) {
            const job = (post.jobs || []).find((j) => j.id === item.id);
            if (job && job.status === "canceled" && job.attempts === 0 && job.ended) {
              cancelVerified++;
              canceled++;
            } else {
              failed++;
              failures.push({
                job: item.id,
                kind: "cancel",
                error: "cancel probe did not reach canceled state",
                last_status: job ? job.status : "missing",
                attempts: job ? job.attempts : null,
              });
            }
          }
        }
      }
    }

    if (active.length) {
      const waitMs =
        30000 +
        active.length * 1000 +
        (b === 0 ? opts.timeoutJobs * (PROBE_TIMEOUT_SECS + 7) * 1000 : 0);
      const snapshot = await waitForJobs(active, waitMs);
      for (const item of active) {
        const job = snapshot.get(item.id);
        if (!job || !terminalStatuses.has(job.status)) {
          stuck++;
          failures.push({
            job: item.id,
            kind: item.kind,
            error: "job did not finish in time",
            last_status: job ? job.status : "missing",
          });
          continue;
        }
        if (item.kind === "echo") {
          if (job.attempts !== 1) retries++;
          if (job.status === "done" && job.exit_code === 0) {
            done++;
            if (String(job.output || "").trim() !== item.marker) {
              badOutput++;
              failures.push({
                job: item.id,
                kind: "echo",
                error: "unexpected output",
                output: String(job.output || "").slice(0, 80),
              });
            }
          } else {
            failed++;
            failures.push({
              job: item.id,
              kind: "echo",
              status: job.status,
              exit_code: job.exit_code,
              error: job.error || "job failed",
            });
          }
        } else if (item.kind === "timeout") {
          if (job.attempts !== 1) retries++;
          const err = String(job.error || "");
          if (job.status === "failed" && err.includes(`timed out after ${PROBE_TIMEOUT_SECS}s`)) {
            timedOut++;
          } else {
            failed++;
            failures.push({
              job: item.id,
              kind: "timeout",
              status: job.status,
              exit_code: job.exit_code,
              error: err || "timeout probe did not time out",
            });
          }
        }
      }
    }

    await maybeSampleResources();
    if (!opts.json) {
      console.log(
        `soak: burst ${b + 1}/${burstCount}: echo ${done}/${opts.jobs} done, cancel ${canceled}/${opts.cancelJobs}, timeout ${timedOut}/${opts.timeoutJobs}, ${failed} unexpected failed, ${stuck} stuck, max queue ${maxQueueDepth}`
      );
    }
    if (stuck > 0) break;
  }

  // Keep the soak open until the target duration has elapsed.
  const soakEnd = soakStart + opts.durationMs;
  if (submitted > 0 && stuck === 0) await idleUntil(soakEnd);

  let finalState = null;
  for (let i = 0; i < 5; i++) {
    finalState = (await getState(true)).data;
    await sleep(50);
  }
  await maybeSampleResources(true);
  const memoryEndMb = await readRssMb(panel.pid);
  const diskEnd = await dirStats(workDir);
  const stateBytes = await fileSize(stateFile);
  const metricsBytes = await fileSize(metricsFile);
  const auditBytes = await fileSize(auditFile);
  const jobResults = await dirStats(join(configDir, "job_results"));

  let metricsSubmitted = 0;
  let metricsDone = 0;
  let metricsFailed = 0;
  try {
    const text = await readFile(metricsFile, "utf8");
    for (const line of text.split(/\r?\n/)) {
      if (!line.trim()) continue;
      try {
        const ev = JSON.parse(line);
        if (ev.kind === "job_submitted") metricsSubmitted++;
        else if (ev.kind === "job_done") metricsDone++;
        else if (ev.kind === "job_failed") metricsFailed++;
      } catch {}
    }
  } catch {}

  let auditJobCancel = 0;
  try {
    const text = await readFile(auditFile, "utf8");
    for (const line of text.split(/\r?\n/)) {
      if (!line.trim()) continue;
      try {
        const ev = JSON.parse(line);
        if (ev.kind === "job_cancel" && ev.result === "ok") auditJobCancel++;
      } catch {}
    }
  } catch {}

  const localPc = (finalState.pcs || []).find((p) => p.local || p.id === finalState.meta.local_pc_id);
  const liveJobs = (finalState.jobs || []).filter((j) => j.status === "queued" || j.status === "running");
  const finalQueue = finalState.queue || {};
  const stateStats = stats(stateLatencies);
  const memValues = resourceSamples.map((s) => s.mem_mb).filter((v) => typeof v === "number");
  const memoryBaseline = memoryStartMb ?? (memValues.length ? memValues[0] : null);
  const memoryMaxMb = memValues.length ? Math.max(...memValues) : null;
  const memoryGrowthMb =
    memoryBaseline !== null && memoryMaxMb !== null ? round(memoryMaxMb - memoryBaseline) : null;
  const diskGrowthBytes = diskEnd.bytes - diskStart.bytes;
  const durationActualS = round((Date.now() - soakStart) / 1000, 1);
  const queueLoadTarget = Math.min(Math.max(1, opts.burstSize - 1), Math.max(1, opts.jobs + opts.cancelJobs));

  const checks = {
    token_gate: tokenGateOk,
    isolated_temp_data: isolationOk,
    profiles_created: profilesOk,
    no_signed_in_accounts: signedInZero,
    profiles_stopped: notRunning,
    all_jobs_submitted:
      submitted === totalJobs &&
      echoSubmitted === opts.jobs &&
      cancelSubmitted === opts.cancelJobs &&
      timeoutSubmitted === opts.timeoutJobs &&
      metricsSubmitted === totalJobs,
    all_echo_jobs_done:
      done === opts.jobs && failed === 0 && badOutput === 0 && metricsDone === opts.jobs,
    cancel_path_ok:
      canceled === opts.cancelJobs &&
      cancelPreconditionOk === opts.cancelJobs &&
      cancelRequestsOk === opts.cancelJobs &&
      cancelVerified === opts.cancelJobs &&
      auditJobCancel === opts.cancelJobs,
    timeout_path_ok: timedOut === opts.timeoutJobs && metricsFailed === opts.timeoutJobs,
    queue_load_observed: maxQueueDepth >= queueLoadTarget,
    no_stuck_jobs: stuck === 0 && liveJobs.length === 0 && finalQueue.queued === 0 && finalQueue.running === 0,
    no_job_retries: retries === 0,
    job_counters_match: Boolean(
      localPc &&
        localPc.jobs_done === opts.jobs &&
        localPc.jobs_failed === opts.timeoutJobs &&
        finalState.insights &&
        finalState.insights.jobs_done === opts.jobs &&
        finalState.insights.jobs_failed === opts.timeoutJobs &&
        metricsDone === opts.jobs &&
        metricsFailed === opts.timeoutJobs
    ),
    state_refresh_under_limit: stateStats.count > 0 && stateStats.max < opts.maxStateMs,
    memory_stable: memoryGrowthMb !== null && memoryGrowthMb <= opts.maxMemGrowthMb,
    disk_bounded:
      diskGrowthBytes <= opts.maxDiskGrowthMb * 1048576 &&
      stateBytes <= opts.maxStateFileMb * 1048576 &&
      jobResults.files === 0,
  };
  const pass = Object.values(checks).every(Boolean);
  const durationTargetMet = durationActualS >= opts.durationMs / 1000 - 0.5;

  const summary = {
    test: "T175 safe soak",
    full_t175_target: fullT175Target,
    safe_mode: true,
    signed_in_accounts: initial.signed_in_count,
    profiles: opts.profiles,
    jobs_target: opts.jobs,
    cancel_jobs_target: opts.cancelJobs,
    timeout_jobs_target: opts.timeoutJobs,
    burst_size: opts.burstSize,
    jobs_submitted: submitted,
    jobs_done: done,
    jobs_canceled: canceled,
    jobs_timed_out: timedOut,
    jobs_failed: failed,
    jobs_bad_output: badOutput,
    jobs_stuck: stuck,
    jobs_retried: retries,
    max_queue_depth: maxQueueDepth,
    queue_load_target: queueLoadTarget,
    duration_target_s: round(opts.durationMs / 1000, 1),
    duration_actual_s: durationActualS,
    duration_target_met: durationTargetMet,
    state_refresh_ms: stateStats,
    state_refresh_limit_ms: opts.maxStateMs,
    memory_mb: {
      start: memoryBaseline,
      end: memoryEndMb,
      max: memoryMaxMb,
      growth_max: memoryGrowthMb,
      limit_growth: opts.maxMemGrowthMb,
    },
    disk_bytes: {
      start: diskStart.bytes,
      end: diskEnd.bytes,
      growth: diskGrowthBytes,
      limit_growth: opts.maxDiskGrowthMb * 1048576,
      coordinator_json: stateBytes,
      metrics_jsonl: metricsBytes,
      audit_jsonl: auditBytes,
      job_results_files: jobResults.files,
      metrics_start_bytes: metricsStart,
      audit_start_bytes: auditStart,
    },
    queue_end: { queued: finalQueue.queued ?? null, running: finalQueue.running ?? null },
    local_jobs_done: localPc ? localPc.jobs_done : null,
    metrics_job_done_events: metricsDone,
    metrics_job_failed_events: metricsFailed,
    metrics_job_submitted_events: metricsSubmitted,
    audit_job_cancel_events: auditJobCancel,
    failures: failures.slice(0, 20),
    checks,
    partial_run: !durationTargetMet || !fullT175Target,
    soak_pass: pass,
    temp_dir: opts.keep ? workDir : undefined,
  };

  if (!opts.json) {
    console.log(`soak: duration ${summary.duration_actual_s} s / target ${summary.duration_target_s} s`);
    console.log(
      `soak: profiles ${opts.profiles} (${initial.signed_in_count} signed in, ${notRunning ? 0 : "some"} running)`
    );
    console.log(
      `soak: echo jobs ${done}/${opts.jobs} done, cancel ${canceled}/${opts.cancelJobs}, timeout ${timedOut}/${opts.timeoutJobs}; ${failed} unexpected failed, ${stuck} stuck, ${retries} retried`
    );
    console.log(
      `soak: bursts ${burstCount} x ${opts.burstSize}, max queue depth ${maxQueueDepth} (need >= ${queueLoadTarget})`
    );
    console.log(
      `soak: state refresh ms count=${stateStats.count} p50=${stateStats.p50} p95=${stateStats.p95} max=${stateStats.max}`
    );
    console.log(
      `soak: memory MB start=${memoryBaseline} end=${memoryEndMb} max=${memoryMaxMb} growth=${memoryGrowthMb}`
    );
    console.log(
      `soak: disk bytes start=${diskStart.bytes} end=${diskEnd.bytes} growth=${diskGrowthBytes} state=${stateBytes}`
    );
    for (const [name, ok] of Object.entries(checks)) {
      if (!ok) console.log(`soak: check failed: ${name}`);
    }
    if (failures.length) console.log(`soak: first failure: ${JSON.stringify(failures[0])}`);
    console.log(`soak_pass: ${pass}`);
    if (summary.partial_run) console.log("soak_note: short or reduced run; this is not the full T175 proof");
    if (!durationTargetMet) console.log("soak_note: run ended before the target duration");
    if (opts.keep) console.log(`soak: kept temp data at ${workDir}`);
    console.log("soak_summary: " + JSON.stringify(summary));
  } else {
    console.log(JSON.stringify(summary, null, 2));
  }

  exitCode = pass ? 0 : 1;
} catch (e) {
  if (!opts.json) {
    console.error(`soak: error: ${e && e.message ? e.message : String(e)}`);
  } else {
    console.log(JSON.stringify({ test: "T175 safe soak", soak_pass: false, error: e && e.message ? e.message : String(e) }, null, 2));
  }
  exitCode = 1;
} finally {
  await cleanup();
  if (!opts.keep) await rm(workDir, { recursive: true, force: true }).catch(() => {});
}

process.exit(exitCode);
