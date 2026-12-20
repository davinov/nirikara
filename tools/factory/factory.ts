// A local page that shows the software factory: what needs you, what runs now, what waits on bots.
//
// It reads GitHub with your own `gh` login, so no token goes to the browser.
// The page reloads itself every minute.
// Codex only reviews the PRs of team members on its own, not the agent's. So the page has an
// "Ask for a review" button: it posts "@codex review" as you, and Codex accepts that.
// The tester runs once per PR. "Ask for a test" posts "@claude test" as you, to test again.
// "Fix" on a failed CI, a review with changes or a conflict asks the agent to fix it, also as you.
// "Squash and merge" shows when every check passed.
// GitHub holds some runs until you approve them (for example a Check run after a bot's push).
// The CI row then shows "Approve", which approves the held runs of the PR's commit.
// A PR shows the issues it closes, so an issue with an open PR has no card of its own.
// A PR shows a risk badge, from the paths and the code its diff touches (see RISK_PATHS).
//
// It needs Bun 1.5 or newer. From this folder:
//
//     bun factory.ts          # then open http://localhost:8765
//     bun factory.ts 9000     # another port
//     bun test                # check the sorting rules
//     bun run build           # one program: dist/factory

// The website's logo, inlined in the program at build time.
import logoSvg from "../../website/public/favicon.svg" with { type: "text" };

const REPO = "davinov/nirikara";
const LOGO = `data:image/svg+xml,${encodeURIComponent(logoSvg)}`;
export const AGENT = "claude";
export const CODEX = "chatgpt-codex-connector";
export const TEST_MARK = "<!-- nirikara-test -->";
// What each button posts on the PR, as you.
const COMMENTS: Record<string, string> = {
  "/ask-codex": "@codex review",
  "/ask-test": "@claude test",
  "/fix-ci": "@claude CI fails on this PR. Read the failing checks with `gh pr checks` and `gh run view --log-failed`, and fix them.",
  "/fix-review": "@claude Address the open review threads. Fix what is valid, and reply in each thread with what you did or why not.",
  "/fix-conflicts": "@claude This PR has conflicts with main. Merge main into the branch, fix the conflicts, and push.",
};

const QUERY = `
query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) {
  issues(states: OPEN, first: 100) { nodes {
    number title url status { name }
    comments(last: 1) { nodes { author { login } body } } } }
  pullRequests(states: OPEN, first: 50) { nodes {
    number title url isDraft headRefOid mergeable
    closingIssuesReferences(first: 5) { nodes { number title url status { name } } }
    comments(last: 30) { nodes { author { login __typename } body url createdAt updatedAt } }
    reviewThreads(last: 30) { nodes { isResolved comments(first: 1) { nodes { author { login } url } } } }
    commits(last: 1) { nodes { commit { committedDate statusCheckRollup { state } } } } } } } }
`;

// GitHub's JSON, as it comes.
type Any = any;
// One step of a card, always in the same slot. State is "good", "bad", "warn", "stale", "run", "now" or "idle".
// ask: the path of the button that asks for this step again, shown on cards that need you.
export type Step = { name: string; state: string; label: string; url?: string; ask?: string };
type Entry = { kind: string; item: Any; why: string; tone: string; run: Any; steps: Step[] };
type Buckets = Record<"you" | "running" | "bots", Entry[]>;

async function ghText(...args: string[]): Promise<string> {
  const p = Bun.spawn(["gh", ...args], { stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([new Response(p.stdout).text(), new Response(p.stderr).text(), p.exited]);
  if (code !== 0) throw Object.assign(new Error(err), { stderr: err });
  return out;
}

const gh = async (...args: string[]): Promise<Any> => JSON.parse(await ghText(...args));

type Level = "high" | "medium";
export type Risk = { level: Level | "low"; why: string[] };
// Paths where a mistake costs the most. "high": read the code. "medium": look at it.
const RISK_PATHS: [Level, string, RegExp][] = [
  ["high", "lock screen", /^crates\/lock\/|^crates\/core\/src\/auth\.rs$|^contrib\/pam\.d\//],
  ["high", "polkit", /^crates\/modules\/src\/polkit\//],
  ["high", "CI", /^\.github\//],
  ["high", "factory", /^tools\/factory\//],
  ["high", "plugin loading", /^crates\/plugin\/|^crates\/modules\/src\/plugins\.rs$/],
  ["high", "install scripts", /^scripts\/install\.sh$|^contrib\/arch\/.*\.install$/],
  ["medium", "core", /^crates\/core\//],
  ["medium", "config format", /^crates\/config\//],
  ["medium", "packaging", /^contrib\/arch\//],
  ["medium", "dependencies", /(^|\/)(Cargo\.toml|Cargo\.lock|package\.json)$/],
];
// Added code that needs a look, wherever it is.
const RISK_CODE: [Level, string, RegExp][] = [
  ["high", "unsafe code", /\bunsafe\b/],
  ["medium", "secrets", /password|passphrase|secret|keyring/i],
  ["medium", "runs programs", /Command::new|Subprocess|spawn_command_line|Bun\.spawn/],
  ["medium", "exports D-Bus", /register_object|own_name/],
];
// Each plugin starts with the same unsafe entry point. These lines are not "unsafe code".
const PLUGIN_ENTRY = /^\+(#\[unsafe\(no_mangle\)\]|pub unsafe extern "C" fn peas_register_types\(.*\) \{| {4}unsafe \{)$/;
const BIG_DIFF = 500;

/** The risk of a unified diff: its level, and the reasons, the high ones first. */
export function risk(diff: string): Risk {
  const found = new Map<string, Level>();
  let file = "";
  let hunk = false;
  let lines = 0;
  for (const line of diff.split("\n")) {
    const m = line.match(/^diff --git a\/\S+ b\/(\S+)/);
    if (m) {
      [file, hunk] = [m[1], false];
      for (const [level, why, re] of RISK_PATHS) if (re.test(file)) found.set(why, level);
    } else if (line.startsWith("@@")) {
      hunk = true;
    } else if (hunk && (line[0] === "+" || line[0] === "-")) {
      lines++;
      if (line[0] === "+" && /\.(rs|ts)$/.test(file)) {
        const entry = /^plugins\/[^/]+\/src\/lib\.rs$/.test(file) && PLUGIN_ENTRY.test(line);
        for (const [level, why, re] of RISK_CODE) {
          if (re.test(line) && !(entry && why === "unsafe code")) found.set(why, level);
        }
      }
    }
  }
  if (lines > BIG_DIFF) found.set(`${lines} lines`, "medium");
  const why = [...found.keys()].sort((a, b) => Number(found.get(a) === "medium") - Number(found.get(b) === "medium"));
  return { level: why.length === 0 ? "low" : found.get(why[0])!, why };
}

// The risk of each head commit, so the page reads each diff once.
const risks = new Map<string, Risk>();

async function riskOf(pr: Any): Promise<Risk> {
  const known = risks.get(pr.headRefOid);
  if (known) return known;
  try {
    const r = risk(await ghText("pr", "diff", String(pr.number), "-R", REPO));
    risks.set(pr.headRefOid, r);
    return r;
  } catch {
    // GitHub refuses very large diffs. Not cached: the page tries again on the next load.
    return { level: "high", why: ["diff too large to read"] };
  }
}

async function fetchAll(): Promise<[Any[], Any[], Any[]]> {
  const [owner, name] = REPO.split("/");
  const [data, runs] = await Promise.all([
    gh("api", "graphql", "-f", `query=${QUERY}`, "-F", `owner=${owner}`, "-F", `name=${name}`),
    gh("run", "list", "-R", REPO, "--limit", "40",
      "--json", "workflowName,status,conclusion,displayTitle,url,startedAt,updatedAt,headSha"),
  ]);
  const repo = data.data.repository;
  const prs: Any[] = repo.pullRequests.nodes;
  await Promise.all(prs.map(async (pr) => { pr.risk = await riskOf(pr); }));
  return [repo.issues.nodes, prs, runs];
}

/** Codex's own state, from the JSON it hides in its summary comment, and when it last changed. */
function codexState(pr: Any): Any {
  const comments: Any[] = pr.comments.nodes;
  for (const c of [...comments].reverse()) {
    if (c.author?.login === CODEX) {
      const m = c.body.match(/codex-review-state:v1 (\{.*?\}) -->/);
      if (m) {
        // Link to Codex's last comment: its newest review receipt.
        const last = comments.filter((d) => d.author?.login === CODEX).at(-1);
        return { ...JSON.parse(m[1]).code_review, at: c.updatedAt, url: last.url };
      }
    }
  }
  return null;
}

/** The link to the first open Codex thread. */
function openThread(pr: Any): string | null {
  for (const t of pr.reviewThreads.nodes) {
    const first = t.comments.nodes[0] ?? {};
    if (!t.isResolved && first.author?.login === CODEX) return first.url;
  }
  return null;
}

/** True when a person asked "@codex review" after Codex's last answer. Codex ignores bots. */
function askedCodex(pr: Any, codex: Any): boolean {
  const asks: string[] = pr.comments.nodes
    .filter((c: Any) => c.body.trim().startsWith("@codex review") && c.author?.__typename === "User")
    .map((c: Any) => c.createdAt);
  return asks.length > 0 && (!codex || asks.reduce((a, b) => (a > b ? a : b)) > codex.at);
}

/** The last test report: its result, link, and whether a commit came after it. */
function testResult(pr: Any): [string | null, string | null, boolean] {
  const head = pr.commits.nodes[0]?.commit?.committedDate;
  for (const c of [...pr.comments.nodes].reverse()) {
    if (c.body.startsWith(TEST_MARK)) {
      const m = c.body.match(/^\**Result:\** *(pass|fail)/im);
      return [m ? m[1].toLowerCase() : "?", c.url, !!head && head > c.createdAt];
    }
  }
  return [null, null, false];
}

const FAILED = ["failure", "timed_out", "startup_failure"];
// The issue status flow, as the project board has it.
const FLOW = ["Draft", "Backlog", "Todo", "In progress", "In review"];

/** The four checks of a PR: CI, review, test and conflicts. The agent is not a check: its runs show on the card's last line. */
function prSteps(pr: Any, ci: string | undefined, codex: Any, asked: boolean, old: boolean,
  test: string | null, testUrl: string | null, stale = false, held: Any = null): Step[] {
  const checks = `${pr.url}/checks`;
  const ciStep: Step = held ? { name: "CI", state: "warn", label: "Needs approval", url: held.url, ask: "/approve" }
    : ci === "PENDING" || ci === "EXPECTED" ? { name: "CI", state: "run", label: "Running", url: checks }
    : ci === "SUCCESS" ? { name: "CI", state: "good", label: "Passed", url: checks }
    : ci === "FAILURE" || ci === "ERROR" ? { name: "CI", state: "bad", label: "Failed", url: checks, ask: "/fix-ci" }
    : { name: "CI", state: "idle", label: "No checks" };
  const review: Step = asked || (codex && codex.status !== "completed")
    ? { name: "Review", state: "run", label: "In progress", url: codex?.url }
    : !codex ? { name: "Review", state: "idle", label: "Not asked", ask: "/ask-codex" }
    : old ? { name: "Review", state: "stale", label: "Stale: older commit", url: codex.url, ask: "/ask-codex" }
    : codex.has_unresolved_findings
    ? { name: "Review", state: "warn", label: "Changes requested", url: openThread(pr) ?? codex.url, ask: "/fix-review" }
    : { name: "Review", state: "good", label: "Passed", url: codex.url };
  // The tester runs once per PR. After that, you ask for a new test.
  const testStep: Step = test && stale
    ? { name: "Test", state: "stale", label: "Stale: older commit", url: testUrl!, ask: "/ask-test" }
    : test === "pass" ? { name: "Test", state: "good", label: "Passed", url: testUrl! }
    : test === "fail" ? { name: "Test", state: "bad", label: "Failed", url: testUrl! }
    : test ? { name: "Test", state: "warn", label: "No result", url: testUrl! }
    : { name: "Test", state: "idle", label: "No test yet", ask: "/ask-test" };
  const branch: Step = pr.mergeable === "CONFLICTING"
    ? { name: "Branch", state: "bad", label: "Conflicts", url: pr.url, ask: "/fix-conflicts" }
    : pr.mergeable === "MERGEABLE" ? { name: "Branch", state: "good", label: "No conflicts" }
    : { name: "Branch", state: "idle", label: "Checking" };
  return [ciStep, review, testStep, branch];
}

/** The issue's place in the status flow: done steps, the current one, and the ones to come. */
function flow(status: string | undefined, run: Any): Step[] {
  const at = status === "Done" ? FLOW.length : FLOW.indexOf(status ?? "");
  return FLOW.map((name, i) => ({ name, label: name, url: i === at ? run?.url : undefined,
    state: at < 0 || i > at ? "idle" : i < at ? "good" : run ? "run" : "now" }));
}

/** Put each open item in one bucket: "you", "running" or "bots". Returns the buckets. */
export function sort(issues: Any[], prs: Any[], runs: Any[]): Buckets {
  const active = new Map<string, Any>();
  for (const r of runs) {
    if (["in_progress", "queued", "waiting", "pending"].includes(r.status) && !active.has(r.displayTitle)) {
      active.set(r.displayTitle, r);
    }
  }
  const buckets: Buckets = { you: [], running: [], bots: [] };
  const add = (bucket: keyof Buckets, kind: string, item: Any, why: string,
    { tone = "", run = null as Any, steps = [] as Step[] } = {}) => {
    buckets[bucket].push({ kind, item, why, tone, run, steps });
  };

  const inPr = new Set<number>();
  for (const pr of prs) {
    const closes: Any[] = pr.closingIssuesReferences.nodes;
    for (const i of closes) inPr.add(i.number);
    const titles = [pr.title, ...closes.map((i) => i.title)];
    const title = titles.find((t) => active.has(t));
    const run = title === undefined ? null : active.get(title);
    const ci = pr.commits.nodes[0]?.commit?.statusCheckRollup ?? {};
    const codex = codexState(pr);
    const asked = askedCodex(pr, codex);
    // Codex reviews your pushes on its own, but not the agent's.
    const old = !!codex && !pr.headRefOid.startsWith(codex.commit_sha || "-");
    const [test, testUrl, stale] = testResult(pr);
    const held = runs.find((r) => r.conclusion === "action_required" && r.headSha === pr.headRefOid);
    const steps = prSteps(pr, ci.state, codex, asked, old, test, testUrl, stale, held);
    if (run) {
      add("running", "PR", pr, run.workflowName, { run, steps });
    } else if (held) {
      add("you", "PR", pr, "Approve the CI run", { tone: "warn", steps });
    } else if (["PENDING", "EXPECTED"].includes(ci.state)) {
      add("bots", "PR", pr, "CI is running", { steps });
    } else if (asked || (codex && codex.status !== "completed")) {
      add("bots", "PR", pr, "Review in progress", { steps });
    } else if (!codex) {
      add("you", "PR", pr, "Ask for a review", { tone: "warn", steps });
    } else if (!pr.isDraft && steps.every((s) => s.state === "good")) {
      add("you", "PR", pr, "Ready to merge", { tone: "good", steps });
    } else {
      add("you", "PR", pr, "Review and merge", { steps });
    }
  }

  for (const issue of issues) {
    const status: string | undefined = issue.status?.name;
    const run = active.get(issue.title);
    const last = issue.comments.nodes[0];
    const said: string = last && last.author?.login === AGENT ? last.body.replace(/^[*_ ]+/, "") : "";
    const steps = flow(status, run);
    if (inPr.has(issue.number)) {
      continue; // its PR card shows it
    } else if (run) {
      add("running", "Issue", issue, status === "Backlog" ? "Triage" : "Implement", { run, steps });
    } else if (status === "Draft") {
      add("you", "Issue", issue, "Judge the new idea", { steps });
    } else if (status === "Backlog") {
      if (said.startsWith("Question:")) add("you", "Issue", issue, "Answer the agent's question", { steps, tone: "warn" });
      else if (said.startsWith("Waiting for your decision:")) {
        add("you", "Issue", issue, "Approve the plan: move it to Todo", { steps, tone: "good" });
      } else add("you", "Issue", issue, "Not triaged", { steps });
    } else if (status === "Todo" || status === "In progress") {
      add("you", "Issue", issue, `${status}, but no agent runs`, { steps, tone: "bad" });
    } else if (status === "In review") {
      add("you", "Issue", issue, "In review, but no open PR", { steps, tone: "bad" });
    } else if (status !== "In review" && status !== "Done") {
      add("you", "Issue", issue, "No status", { steps });
    }
  }

  // A failed run needs you, unless a newer run of the same workflow and title came after it.
  const seen = new Set<string>();
  for (const r of runs) {
    const key = JSON.stringify([r.workflowName, r.displayTitle]);
    if (["skipped", "action_required"].includes(r.conclusion) || seen.has(key)) continue;
    seen.add(key);
    if (FAILED.includes(r.conclusion)) {
      add("you", "Run", { title: r.displayTitle, url: r.url, number: null }, `${r.workflowName} run failed`,
        { tone: "bad" });
    }
  }
  return buckets;
}

function ago(stamp: string): string {
  const s = Math.trunc((Date.now() - Date.parse(stamp)) / 1000);
  return s < 3600 ? `${Math.floor(s / 60)} min ago` : s < 86400 ? `${Math.floor(s / 3600)} h ago`
    : `${Math.floor(s / 86400)} d ago`;
}

// Like Python's html.escape.
const ESC: Record<string, string> = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#x27;" };
const esc = (s: string) => String(s).replace(/[&<>"']/g, (c) => ESC[c]);

// A glyph for each state, so color is never the only sign.
const GLYPH: Record<string, string> = { good: "✓", bad: "✕", warn: "!", stale: "", run: "", now: "•", idle: "" };

const BUTTON: Record<string, string> = { "/fix-ci": "Fix", "/fix-review": "Fix", "/fix-conflicts": "Fix", "/approve": "Approve" };

const link = (url: string | undefined, html: string, cls = "") =>
  url ? `<a class="${cls}" href="${esc(url)}" target="_blank">${html}</a>` : `<span class="${cls}">${html}</span>`;
const icon = (state: string) => `<span class="ico ${state}" aria-hidden="true">${GLYPH[state]}</span>`;

/** An issue's status flow: one dot per status, joined by a line. */
const flowLine = (steps: Step[]) => `<ol class="flow">${steps.map((s) => `<li class="${s.state}" title="${esc(s.label)}">` +
  link(s.url, `${icon(s.state)}<span>${esc(s.label)}</span>`) + "</li>").join("")}</ol>`;

function card(e: Entry, bucket: keyof Buckets): string {
  const it = e.item;
  const num = it.number ? `#${it.number} ` : "";
  const draft = it.isDraft ? '<span class="draft">Draft</span>' : "";
  const r: Risk | undefined = it.risk;
  const badge = !r ? "" : r.level === "low" ? '<span class="pill good">Low risk</span>'
    : `<span class="pill ${r.level === "high" ? "bad" : "warn"}">${r.level === "high" ? "Read it" : "Look at it"}: ` +
      `${esc(r.why.join(", "))}</span>`;
  // The PR steps are rows, like GitHub's checks. The issue steps are a progress line.
  const form = (path: string, text: string, extra = "") =>
    `<form method="post" action="${path}"${extra}><input type="hidden" name="pr" value="${it.number}">` +
    `<input type="hidden" name="sha" value="${esc(it.headRefOid ?? "")}">` +
    `<button title="${esc(COMMENTS[path] ? `Posts: ${COMMENTS[path]}` : "")}">${text}</button></form>`;
  const steps = e.kind === "Issue" ? flowLine(e.steps)
    : e.steps.length
    ? `<div class="steps">${e.steps.map((s) => `<div class="step ${s.state}">${icon(s.state)}<b>${esc(s.name)}</b>` +
      link(s.url, esc(s.label), "label") +
      (s.ask && bucket === "you" ? form(s.ask, BUTTON[s.ask] ?? "Ask") : "") + "</div>").join("")}</div>`
    : "";
  // What the card waits for: you, a run, or a bot.
  const why = e.run ? `${e.why} · since ${ago(e.run.startedAt)}` : e.why;
  let need = "";
  if (bucket === "you" && why !== "Ask for a review") need = link(it.url, esc(why), `need ${e.tone}`);
  else if (bucket !== "you") need = link(e.run?.url, esc(why), "wait");
  // The issues this PR closes, below the PR part, with their status line.
  const closes = (it.closingIssuesReferences?.nodes ?? []).map((i: Any) =>
    `<div class="closes"><a class="title" href="${esc(i.url)}" target="_blank"><span class="kind">Issue #${i.number}</span> ` +
    `${esc(i.title)}</a>${flowLine(flow(i.status?.name, null))}</div>`).join("");
  const merge = e.why === "Ready to merge"
    ? form("/merge", "Squash and merge", ` onsubmit="return confirm('Squash and merge #${it.number}?')"`) : "";
  return `<div class="card"><a class="title" href="${esc(it.url)}" target="_blank">` +
    `<span class="kind">${e.kind} ${num}</span>${esc(it.title)}</a>${draft}${badge ? `<div class="risk">${badge}</div>` : ""}${steps}` +
    `<div class="foot">${need}${merge}</div>${closes}</div>`;
}

async function page(): Promise<string> {
  let issues, prs, runs;
  try {
    [issues, prs, runs] = await fetchAll();
  } catch (err: Any) {
    return `<p>Could not read GitHub: ${esc(err.stderr ?? String(err))}</p>`;
  }
  const b = sort(issues, prs, runs);
  const cols: [string, keyof Buckets][] = [["Needs you", "you"], ["Running now", "running"], ["Waiting on bots", "bots"]];
  const body = cols.map(([title, k]) =>
    `<section><h2>${title} <span class="count">${b[k].length}</span></h2>` +
    (b[k].map((e) => card(e, k)).join("") || '<p class="empty">Nothing</p>') + "</section>").join("");
  const recent = runs.filter((r: Any) => r.status === "completed" && r.conclusion !== "skipped").slice(0, 10);
  const rows = recent.map((r: Any) =>
    `<li><a href="${esc(r.url)}" target="_blank">` +
    `<span class="pill ${r.conclusion === "success" ? "good" : r.conclusion === "action_required" ? "warn" : "bad"}">` +
    `${r.conclusion === "action_required" ? "needs approval" : r.conclusion}</span> ` +
    `${esc(r.workflowName)}: ${esc(r.displayTitle)}</a>` +
    `<span class="when">${ago(r.updatedAt)}</span></li>`).join("");
  const you = b.you.length;
  return `<title>${you ? `(${you}) ` : ""}Factory</title>` +
    `<main>${body}</main><h2 class="recent">Recent runs</h2><ul>${rows}</ul>` +
    `<p class="when">Updated ${new Date().toTimeString().slice(0, 8)}</p>`;
}

// Colors from libadwaita and the website: Adwaita's grays, blue accent and status colors.
const STYLE = `
:root { color-scheme: light dark; --bg: #fafafb; --card: #fff; --fg: #1d1d20; --dim: rgb(0 0 6 / 55%);
  --line: rgb(0 0 6 / 8%); --shade: rgb(0 0 6 / 7%); --accent: #1c71d8; --accent-bg: #3584e4;
  --good: #1b8553; --warn: #9c6e03; --bad: #c01c28; }
@media (prefers-color-scheme: dark) { :root { --bg: #1d1d20; --card: #26262a; --fg: #fff; --dim: rgb(255 255 255 / 60%);
  --line: rgb(255 255 255 / 7%); --shade: rgb(0 0 6 / 30%); --accent: #78aeed;
  --good: #8ff0a4; --warn: #f8e45c; --bad: #ff7b63; } }
html { background: var(--bg); color: var(--fg); }
body { margin: 0 auto; max-width: 1200px; padding: 0 24px 32px;
  font: 15px/1.4 "Adwaita Sans", "Inter Variable", Inter, Cantarell, system-ui, sans-serif; }
/* A faint aurora behind the header, from the logo's colors. */
body::before { content: ""; position: fixed; inset: 0 0 auto; height: 260px; z-index: -1; pointer-events: none;
  background: radial-gradient(40% 100% at 15% 0, rgb(58 168 232 / 16%), transparent),
    radial-gradient(40% 100% at 55% 0, rgb(138 63 208 / 14%), transparent),
    radial-gradient(35% 100% at 90% 0, rgb(192 64 159 / 10%), transparent); }
header { display: flex; align-items: center; gap: 12px; padding: 28px 0 24px; }
header img { width: 40px; height: 40px; }
header h1 { margin: 0; font-size: 20px; font-weight: 800; letter-spacing: -0.01em; }
header h1 span { color: var(--dim); font-weight: 600; }
main { display: grid; grid-template-columns: repeat(3, 1fr); gap: 24px; align-items: start; }
@media (max-width: 800px) { main { grid-template-columns: 1fr; } }
h2 { display: flex; align-items: center; gap: 8px; font-size: 15px; font-weight: 700; margin: 0 0 12px 4px; }
.count { min-width: 22px; padding: 0 7px; box-sizing: border-box; border-radius: 99px; background: var(--line);
  color: var(--dim); font-size: 12px; line-height: 22px; text-align: center; }
.card { background: var(--card); border-radius: 12px; padding: 12px 14px; margin-bottom: 10px;
  box-shadow: 0 0 0 1px var(--line), 0 1px 3px var(--shade); transition: box-shadow 0.15s; }
.card:hover { box-shadow: 0 0 0 2px var(--accent), 0 1px 3px var(--shade); }
.card a { color: inherit; text-decoration: none; }
.card a:hover { text-decoration: underline; }
.title { font-weight: 600; }
.closes { margin-top: 12px; border-top: 1px solid var(--line); padding-top: 10px; }
.draft { margin-left: 6px; padding: 0 6px; border: 1px solid var(--line); border-radius: 6px; color: var(--dim);
  font-size: 12px; font-weight: 700; vertical-align: 1px; }
/* Status icons: a filled disc with a glyph, a spinning ring, or an empty ring. */
.ico { flex: none; display: inline-grid; place-items: center; width: 16px; height: 16px; box-sizing: border-box;
  border-radius: 50%; color: var(--card); font-size: 11px; font-weight: 900; line-height: 1; }
.ico.good { background: var(--good); }
.ico.bad { background: var(--bad); }
.ico.warn { background: var(--warn); }
/* Stale: the result is still there, but for an older commit. Paused, not wrong. */
.ico.stale { background: var(--dim); }
.ico.stale::before { content: ""; width: 6px; height: 7px; box-sizing: border-box;
  border-inline: 2px solid var(--card); }
.ico.now { background: var(--accent); font-size: 16px; }
.ico.idle { border: 1.5px dashed var(--dim); opacity: 0.6; }
.ico.run { border: 2px solid color-mix(in srgb, var(--accent) 25%, transparent); border-top-color: var(--accent);
  animation: spin 1s linear infinite; }
@keyframes spin { to { transform: rotate(1turn); } }
@media (prefers-reduced-motion: reduce) { .ico.run { animation: none; } }
.steps { display: grid; margin-top: 10px; border-top: 1px solid var(--line); padding-top: 6px; }
.step { display: grid; grid-template-columns: 16px 52px 1fr auto; align-items: center; gap: 8px; padding: 3px 0;
  font-size: 13px; }
.step b { font-weight: 600; }
.step .label { color: var(--dim); }
.step.good .label { color: var(--good); }
.step.bad .label { color: var(--bad); }
.step.warn .label { color: var(--warn); }
.step.run .label { color: var(--accent); }
.step.idle { color: var(--dim); }
/* The issue flow: one dot per status, joined by a line. */
.flow { display: grid; grid-template-columns: repeat(5, 1fr); list-style: none; margin: 12px 0 0; padding: 0;
  background: none; box-shadow: none; border-radius: 0; overflow: visible; }
.flow li { position: relative; display: block; padding: 0; border: 0; text-align: center; }
.flow li + li::before { content: ""; position: absolute; top: 7px; right: calc(50% + 12px); left: calc(-50% + 12px);
  border-top: 2px solid var(--line); }
.flow li.good + li::before { border-color: var(--good); }
.flow > li > * { display: flex; flex-direction: column; align-items: center; gap: 4px; }
.flow > li > * > span:last-child { font-size: 11px; color: var(--dim); line-height: 1.2; }
.flow .now > * > span:last-child, .flow .run > * > span:last-child { color: var(--fg); font-weight: 700; }
.foot { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 8px; }
.foot:empty { display: none; }
.card .need { margin-top: 10px; font-size: 13px; font-weight: 700; color: var(--accent); }
.need::before { content: "→ "; }
.need.warn { color: var(--warn); }
.need.bad { color: var(--bad); }
.need.good { color: var(--good); }
.wait { margin-top: 10px; font-size: 13px; color: var(--dim); }
button { margin-top: 10px; font: inherit; font-weight: 700; border: 0; border-radius: 99px; padding: 6px 16px;
  background: var(--accent-bg); color: #fff; cursor: pointer; }
button:hover { filter: brightness(1.08); }
.foot form button { margin-top: 10px; padding: 3px 14px; font-size: 13px; }
.step button { margin: 0; padding: 1px 12px; font-size: 12px; }
:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.kind { color: var(--dim); font-size: 13px; font-weight: 400; }
.pill { display: inline-block; font-size: 12px; font-weight: 700; border-radius: 99px; padding: 2px 10px; margin: 8px 6px 0 0;
  background: var(--line); color: var(--dim); }
a.pill { text-decoration: none; }
/* A long risk badge wraps: a full pill would look like a blob. */
.risk .pill { border-radius: 8px; }
a.pill:hover { text-decoration: underline; }
.pill.accent { color: var(--accent); background: color-mix(in srgb, var(--accent) 15%, transparent); }
.pill.good { color: var(--good); background: color-mix(in srgb, var(--good) 15%, transparent); }
.pill.warn { color: var(--warn); background: color-mix(in srgb, var(--warn) 18%, transparent); }
.pill.bad { color: var(--bad); background: color-mix(in srgb, var(--bad) 15%, transparent); }
.empty { margin: 0; padding: 18px; border-radius: 12px; border: 1px dashed var(--line); text-align: center; }
.empty, .when { color: var(--dim); font-size: 13px; }
.recent { margin-top: 36px; }
/* Like libadwaita's boxed-list. */
ul { list-style: none; padding: 0; margin: 0; background: var(--card); border-radius: 12px;
  box-shadow: 0 0 0 1px var(--line), 0 1px 3px var(--shade); overflow: hidden; }
li { display: flex; align-items: center; justify-content: space-between; gap: 12px; padding: 10px 14px; }
li + li { border-top: 1px solid var(--line); }
li a { color: inherit; text-decoration: none; }
li a:hover { text-decoration: underline; }
li .pill { margin: 0 8px 0 0; }
li .when { white-space: nowrap; }
body > .when { margin: 16px 4px 0; }
`;

export async function handle(req: Request): Promise<Response> {
  const url = new URL(req.url);
  const path = url.pathname + url.search;
  if (req.method === "GET") {
    if (path !== "/") return new Response("Not found", { status: 404 });
    const out = '<!DOCTYPE html><meta charset="utf-8"><meta http-equiv="refresh" content="60">' +
      `<link rel="icon" href="${LOGO}"><meta name="viewport" content="width=device-width, initial-scale=1">` +
      `<style>${STYLE}</style><header><img src="${LOGO}" alt=""><h1>nirikara <span>factory</span></h1></header>` +
      await page();
    return new Response(out, { headers: { "Content-Type": "text/html; charset=utf-8" } });
  }
  if (req.method !== "POST") return new Response("Not implemented", { status: 501 });
  // Another website could post here from your browser: accept only this page's own forms.
  const host = req.headers.get("Host") ?? "";
  if ((!["/merge", "/approve"].includes(path) && !Object.hasOwn(COMMENTS, path)) || req.headers.get("Origin") !== `http://${host}` ||
    !["localhost", "127.0.0.1"].includes(host.split(":")[0])) {
    return new Response("Forbidden", { status: 403 });
  }
  const form = new URLSearchParams(await req.text());
  const pr = form.get("pr") ?? "";
  const sha = form.get("sha") ?? "";
  if (!/^[0-9]+$/.test(pr) || (["/merge", "/approve"].includes(path) && !/^[0-9a-f]{40}$/.test(sha))) {
    return new Response("Bad request", { status: 400 });
  }
  if (path === "/approve") {
    // Approve every held run of the commit the page showed.
    const held = (await gh("run", "list", "-R", REPO, "--commit", sha, "--json", "databaseId,conclusion"))
      .filter((r: Any) => r.conclusion === "action_required");
    for (const r of held) {
      const p = Bun.spawn(["gh", "api", "-X", "POST", `repos/${REPO}/actions/runs/${r.databaseId}/approve`],
        { stdout: "ignore", stderr: "pipe" });
      if (await p.exited) return new Response(await new Response(p.stderr).text(), { status: 502 });
    }
    return new Response(null, { status: 303, headers: { Location: "/" } });
  }
  // Merge only the commit the page showed: if someone pushed since, GitHub refuses.
  const cmd = path === "/merge" ? ["gh", "pr", "merge", pr, "-R", REPO, "--squash", "--match-head-commit", sha]
    : ["gh", "pr", "comment", pr, "-R", REPO, "--body", COMMENTS[path]];
  const p = Bun.spawn(cmd, { stdout: "ignore", stderr: "pipe" });
  if (await p.exited) return new Response(await new Response(p.stderr).text(), { status: 502 });
  return new Response(null, { status: 303, headers: { Location: "/" } });
}

if (import.meta.main) {
  const port = Number(Bun.argv[2] ?? 8765);
  console.log(`Factory: http://localhost:${port}`);
  Bun.serve({ hostname: "127.0.0.1", port, fetch: handle });
}
