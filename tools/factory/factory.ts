// A local page that shows the software factory: what needs you, what runs now, what waits on bots.
//
// It reads GitHub with your own `gh` login, so no token goes to the browser.
// The page reloads itself every minute.
// Codex only reviews the PRs of team members on its own, not the agent's. So the page has an
// "Ask for a review" button: it posts "@codex review" as you, and Codex accepts that.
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

const QUERY = `
query($owner: String!, $name: String!) { repository(owner: $owner, name: $name) {
  issues(states: OPEN, first: 100) { nodes {
    number title url status { name }
    comments(last: 1) { nodes { author { login } body } } } }
  pullRequests(states: OPEN, first: 50) { nodes {
    number title url isDraft headRefOid
    closingIssuesReferences(first: 5) { nodes { number title } }
    comments(last: 30) { nodes { author { login __typename } body url createdAt updatedAt } }
    reviewThreads(last: 30) { nodes { isResolved comments(first: 1) { nodes { author { login } url } } } }
    commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } } } } }
`;

// GitHub's JSON, as it comes.
type Any = any;
// A pill: label, tone, and an optional link.
type Pill = [string, string, string?];
type Entry = { kind: string; item: Any; why: string; tone: string; run: Any; tags: Pill[]; ask: boolean };
type Buckets = Record<"you" | "running" | "bots", Entry[]>;

async function gh(...args: string[]): Promise<Any> {
  const p = Bun.spawn(["gh", ...args], { stdout: "pipe", stderr: "pipe" });
  const [out, err, code] = await Promise.all([new Response(p.stdout).text(), new Response(p.stderr).text(), p.exited]);
  if (code !== 0) throw Object.assign(new Error(err), { stderr: err });
  return JSON.parse(out);
}

async function fetchAll(): Promise<[Any[], Any[], Any[]]> {
  const [owner, name] = REPO.split("/");
  const [data, runs] = await Promise.all([
    gh("api", "graphql", "-f", `query=${QUERY}`, "-F", `owner=${owner}`, "-F", `name=${name}`),
    gh("run", "list", "-R", REPO, "--limit", "40",
      "--json", "workflowName,status,conclusion,displayTitle,url,startedAt,updatedAt"),
  ]);
  const repo = data.data.repository;
  return [repo.issues.nodes, repo.pullRequests.nodes, runs];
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

function testResult(pr: Any): [string | null, string | null] {
  for (const c of [...pr.comments.nodes].reverse()) {
    if (c.body.startsWith(TEST_MARK)) {
      const m = c.body.match(/^\**Result:\** *(pass|fail)/im);
      return [m ? m[1].toLowerCase() : "?", c.url];
    }
  }
  return [null, null];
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
    { tone = "", run = null as Any, tags = [] as Pill[], ask = false } = {}) => {
    buckets[bucket].push({ kind, item, why, tone, run, tags, ask });
  };

  const inPr = new Set<number>();
  for (const pr of prs) {
    const closes: Any[] = pr.closingIssuesReferences.nodes;
    for (const i of closes) inPr.add(i.number);
    const title = [pr.title, ...closes.map((i) => i.title)].find((t) => active.has(t));
    const run = title === undefined ? null : active.get(title);
    const ci = pr.commits.nodes[0]?.commit?.statusCheckRollup ?? {};
    const codex = codexState(pr);
    const [test, testUrl] = testResult(pr);
    if (run) {
      add("running", "PR", pr, run.workflowName, { run });
    } else if (["PENDING", "EXPECTED"].includes(ci.state)) {
      add("bots", "PR", pr, "CI is running");
    } else if (askedCodex(pr, codex) || (codex && codex.status !== "completed")) {
      add("bots", "PR", pr, "Review in progress");
    } else if (!codex) {
      add("you", "PR", pr, "Ask for a review", { tone: "warn", ask: true });
    } else {
      // Codex reviews your pushes on its own, but not the agent's.
      const old = !pr.headRefOid.startsWith(codex.commit_sha || "-");
      const tags: Pill[] = [];
      if (["FAILURE", "ERROR"].includes(ci.state)) tags.push(["CI fails", "bad"]);
      if (old) tags.push(["Review stale", "warn", codex.url]);
      else if (codex.has_unresolved_findings) tags.push(["Changes requested", "warn", openThread(pr) ?? codex.url]);
      else tags.push(["Review passed", "good", codex.url]);
      if (test) tags.push([`Test ${test}`, test === "pass" ? "good" : "bad", testUrl ?? undefined]);
      if (pr.isDraft) tags.push(["Draft", ""]);
      add("you", "PR", pr, "Review and merge", { tags, ask: old });
    }
  }

  for (const issue of issues) {
    const status: string | undefined = issue.status?.name;
    const run = active.get(issue.title);
    const last = issue.comments.nodes[0];
    const said: string = last && last.author?.login === AGENT ? last.body.replace(/^[*_ ]+/, "") : "";
    if (run) {
      add("running", "Issue", issue, status === "Backlog" ? "Triage" : "Implement", { run });
    } else if (status === "Draft") {
      add("you", "Issue", issue, "New idea: judge it");
    } else if (status === "Backlog") {
      if (said.startsWith("Question:")) add("you", "Issue", issue, "Agent asks a question", { tone: "warn" });
      else if (said.startsWith("Waiting for your decision:")) {
        add("you", "Issue", issue, "Plan ready: move to Todo to start", { tone: "good" });
      } else add("you", "Issue", issue, "Not triaged");
    } else if (status === "Todo" || status === "In progress") {
      add("you", "Issue", issue, `${status}, but no agent runs`, { tone: "bad" });
    } else if (status === "In review" && !inPr.has(issue.number)) {
      add("you", "Issue", issue, "In review, but no open PR", { tone: "bad" });
    } else if (status !== "In review" && status !== "Done") {
      add("you", "Issue", issue, "No status");
    }
  }

  // A failed run needs you, unless a newer run of the same workflow and title came after it.
  const seen = new Set<string>();
  for (const r of runs) {
    const key = JSON.stringify([r.workflowName, r.displayTitle]);
    if (r.conclusion === "skipped" || seen.has(key)) continue;
    seen.add(key);
    if (["failure", "timed_out", "startup_failure"].includes(r.conclusion)) {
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

function card(e: Entry): string {
  const it = e.item;
  const num = it.number ? `#${it.number} ` : "";
  let pills: Pill[] = [[e.why, e.tone], ...e.tags];
  if (e.run) pills = [[`${e.why} · since ${ago(e.run.startedAt)}`, "accent", e.run.url]];
  const pillHtml = pills.map(([label, tone, url]) => url
    ? `<a class="pill ${tone}" href="${esc(url)}" target="_blank">${esc(label)}</a>`
    : `<span class="pill ${tone}">${esc(label)}</span>`).join("");
  const ask = e.ask
    ? `<form method="post" action="/ask-codex"><input type="hidden" name="pr" value="${it.number}">` +
      "<button>Ask for a review</button></form>"
    : "";
  return `<div class="card"><a href="${esc(it.url)}" target="_blank">` +
    `<span class="kind">${e.kind} ${num}</span>${esc(it.title)}</a><div>${pillHtml}</div>${ask}</div>`;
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
    (b[k].map(card).join("") || '<p class="empty">Nothing</p>') + "</section>").join("");
  const recent = runs.filter((r: Any) => r.status === "completed" && r.conclusion !== "skipped").slice(0, 10);
  const rows = recent.map((r: Any) =>
    `<li><a href="${esc(r.url)}" target="_blank">` +
    `<span class="pill ${r.conclusion === "success" ? "good" : "bad"}">${r.conclusion}</span> ` +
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
.card > a { display: block; color: inherit; text-decoration: none; font-weight: 600; }
button { margin-top: 10px; font: inherit; font-weight: 700; border: 0; border-radius: 99px; padding: 6px 16px;
  background: var(--accent-bg); color: #fff; cursor: pointer; }
button:hover { filter: brightness(1.08); }
:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
.kind { color: var(--dim); font-size: 13px; font-weight: 400; }
.pill { display: inline-block; font-size: 12px; font-weight: 700; border-radius: 99px; padding: 2px 10px; margin: 8px 6px 0 0;
  background: var(--line); color: var(--dim); }
a.pill { text-decoration: none; }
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
  if (path !== "/ask-codex" || req.headers.get("Origin") !== `http://${host}` ||
    !["localhost", "127.0.0.1"].includes(host.split(":")[0])) {
    return new Response("Forbidden", { status: 403 });
  }
  const pr = new URLSearchParams(await req.text()).get("pr") ?? "";
  if (!/^[0-9]+$/.test(pr)) return new Response("Bad request", { status: 400 });
  await Bun.spawn(["gh", "pr", "comment", pr, "-R", REPO, "--body", "@codex review"]).exited;
  return new Response(null, { status: 303, headers: { Location: "/" } });
}

if (import.meta.main) {
  const port = Number(Bun.argv[2] ?? 8765);
  console.log(`Factory: http://localhost:${port}`);
  Bun.serve({ hostname: "127.0.0.1", port, fetch: handle });
}
