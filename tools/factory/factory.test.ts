import { expect, test } from "bun:test";
import { AGENT, CODEX, type Step, TEST_MARK, handle, risk, sort } from "./factory.ts";

function pr(title: string, { codex = "", ci = "SUCCESS", test = "", seen = "abc", asked = "", pushed = "2026-01-01T08:00:00Z",
  mergeable = "MERGEABLE", closes = [] as any[] } = {}) {
  const comments: any[] = [];
  if (codex) {
    const state = { code_review: { status: "completed", has_unresolved_findings: codex === "remarks", commit_sha: seen } };
    comments.push({ author: { login: CODEX }, body: `x <!-- codex-review-state:v1 ${JSON.stringify(state)} -->`, url: "u",
      createdAt: "2026-01-01T10:00:00Z", updatedAt: "2026-01-01T10:00:00Z" });
  }
  if (test) comments.push({ author: { login: AGENT }, body: `${TEST_MARK}\nok\nResult: ${test}`, url: "t",
    createdAt: "2026-01-01T10:00:00Z" });
  if (asked) {
    comments.push({ author: { login: "me", __typename: "User" }, body: "@codex review", createdAt: asked });
    // Ignored by Codex, and so by the page.
    comments.push({ author: { login: "github-actions", __typename: "Bot" }, body: "@codex review",
      createdAt: "2026-01-01T11:00:00Z" });
  }
  return { number: 1, title, url: "", isDraft: false, closingIssuesReferences: { nodes: closes },
    headRefOid: "abcdef", mergeable, reviewThreads: { nodes: [] },
    comments: { nodes: comments }, commits: { nodes: [{ commit: { committedDate: pushed, statusCheckRollup: { state: ci } } }] } };
}

function issue(title: string, status: string, said = "") {
  const nodes = said ? [{ author: { login: AGENT }, body: said }] : [];
  return { number: 2, title, url: "", status: { name: status }, comments: { nodes } };
}

test("sort puts each item in the right bucket", () => {
  const runs = [
    { workflowName: "Agent", status: "in_progress", conclusion: "", displayTitle: "busy", url: "", updatedAt: "" },
    { workflowName: "Check", status: "completed", conclusion: "success", displayTitle: "x", url: "", updatedAt: "" },
    { workflowName: "Check", status: "completed", conclusion: "failure", displayTitle: "x", url: "", updatedAt: "" },
  ];
  const b = sort(
    [issue("busy", "Todo"), issue("q", "Backlog", "**Question:** which one?"), issue("stuck", "In progress"),
      issue("done", "In review")],
    [pr("ready", { codex: "ok", test: "pass" }), pr("no codex"), pr("ci", { codex: "ok", ci: "PENDING" }),
      pr("asked", { asked: "2026-01-01T09:00:00Z" }), pr("answered", { codex: "ok", asked: "2026-01-01T09:00:00Z" }),
      pr("old", { codex: "ok", seen: "123" }),
      pr("pushed", { codex: "ok", test: "pass", pushed: "2026-01-01T12:00:00Z" })],
    runs);
  const where: Record<string, [string, string]> = {};
  const ask = new Set<string>();
  const askTest = new Set<string>();
  const steps: Record<string, string[]> = {};
  for (const [k, es] of Object.entries(b)) {
    for (const e of es) {
      where[e.item.title] = [k, e.why];
      steps[e.item.title] = e.steps.map((s: Step) => `${s.name}: ${s.state} ${s.label}`);
      // The ask buttons show only on cards that need you.
      if (k === "you" && e.steps.some((s: Step) => s.ask === "/ask-codex")) ask.add(e.item.title);
      if (k === "you" && e.steps.some((s: Step) => s.ask === "/ask-test")) askTest.add(e.item.title);
    }
  }
  expect(where.busy).toEqual(["running", "Implement"]);
  expect(where.q).toEqual(["you", "Answer the agent's question"]);
  expect(where.stuck[0]).toBe("you");
  expect(where.done).toEqual(["you", "In review, but no open PR"]);
  expect(where.ready).toEqual(["you", "Ready to merge"]);
  expect(where["no codex"]).toEqual(["you", "Ask for a review"]);
  expect(where.asked).toEqual(["bots", "Review in progress"]);
  expect(where.answered[0]).toBe("you");
  expect(ask).toEqual(new Set(["no codex", "old"])); // Codex's review of "old" is for an older commit
  // The tester runs once per PR: a commit after its report makes it stale, and you ask again.
  expect(steps.pushed[2]).toBe("Test: stale Stale: older commit");
  expect(steps.ready[2]).toBe("Test: good Passed");
  expect(askTest).toEqual(new Set(["no codex", "answered", "old", "pushed"]));
  expect(where.ci).toEqual(["bots", "CI is running"]);
  expect(where.x).toBeUndefined(); // the newer run passed

  // Each PR shows the same four checks, in the same order, even before they happen.
  expect(steps.ready).toEqual(["CI: good Passed", "Review: good Passed", "Test: good Passed", "Branch: good No conflicts"]);
  expect(steps["no codex"]).toEqual(["CI: good Passed", "Review: idle Not asked",
    "Test: idle No test yet", "Branch: good No conflicts"]);
  expect(steps.ci[0]).toBe("CI: run Running");
  expect(steps.asked[1]).toBe("Review: run In progress");
  expect(steps.old[1]).toBe("Review: stale Stale: older commit");
  // Issues show where they are in the status flow.
  expect(steps.busy).toEqual(["Draft: good Draft", "Backlog: good Backlog", "Todo: run Todo",
    "In progress: idle In progress", "In review: idle In review"]);
  expect(b.you.find((e) => e.item.title === "q")!.steps.map((s: Step) => s.state)).toEqual(["good", "now", "idle", "idle", "idle"]);
});

test("PR steps show failures and link to their source", () => {
  const p = pr("broken", { codex: "remarks", ci: "FAILURE", test: "fail", mergeable: "CONFLICTING" });
  (p.reviewThreads.nodes as any[]).push({ isResolved: false,
    comments: { nodes: [{ author: { login: CODEX }, url: "thread" }] } });
  const runs = [{ workflowName: "Agent", status: "completed", conclusion: "failure", displayTitle: "broken", url: "run" }];
  const you = sort([], [p], runs).you;
  const e = you.find((e) => e.kind === "PR")!;
  const by = Object.fromEntries(e.steps.map((s: Step) => [s.name, s]));
  // The agent is not a check: a failed run gets its own card.
  expect(by.Agent).toBeUndefined();
  expect(you.find((e) => e.kind === "Run")!.item.url).toBe("run");
  // Each failure has a button that asks the agent to fix it.
  expect(by.CI).toMatchObject({ state: "bad", ask: "/fix-ci" });
  expect(by.Review).toMatchObject({ state: "warn", label: "Changes requested", url: "thread", ask: "/fix-review" });
  expect(by.Branch).toMatchObject({ state: "bad", label: "Conflicts", ask: "/fix-conflicts" });
  expect(e.why).toBe("Review and merge");
  expect(by.Test).toMatchObject({ state: "bad", label: "Failed", url: "t" });
});

test("the ask buttons refuse posts from other pages", async () => {
  const post = (headers: Record<string, string>, url = "http://localhost:8765/ask-codex") =>
    handle(new Request(url, { method: "POST", headers, body: "pr=1" })).then((r) => r.status);
  expect(await post({ Host: "localhost:8765" })).toBe(403);
  expect(await post({ Host: "localhost:8765", Origin: "http://evil.example" })).toBe(403);
  expect(await post({ Host: "evil.example", Origin: "http://evil.example" })).toBe(403);
  expect(await post({ Host: "localhost:8765", Origin: "http://localhost:8765" }, "http://localhost:8765/ask-codex?x"))
    .toBe(403);
  const bad = new Request("http://localhost:8765/ask-codex", { method: "POST", body: "pr=1;rm",
    headers: { Host: "localhost:8765", Origin: "http://localhost:8765" } });
  expect((await handle(bad)).status).toBe(400);
  expect(await post({ Host: "localhost:8765" }, "http://localhost:8765/ask-test")).toBe(403);
  expect(await post({ Host: "localhost:8765", Origin: "http://evil.example" }, "http://localhost:8765/ask-test")).toBe(403);
  expect(await post({ Host: "localhost:8765", Origin: "http://localhost:8765" }, "http://localhost:8765/__proto__"))
    .toBe(403);
  expect(await post({ Host: "localhost:8765", Origin: "http://evil.example" }, "http://localhost:8765/merge")).toBe(403);
  // A merge needs the full commit id the page showed.
  const merge = (body: string) => handle(new Request("http://localhost:8765/merge", { method: "POST", body,
    headers: { Host: "localhost:8765", Origin: "http://localhost:8765" } })).then((r) => r.status);
  expect(await merge("pr=1")).toBe(400);
  expect(await merge("pr=1&sha=--admin")).toBe(400);
  const approve = await handle(new Request("http://localhost:8765/approve", { method: "POST", body: "pr=1&sha=x",
    headers: { Host: "localhost:8765", Origin: "http://localhost:8765" } }));
  expect(approve.status).toBe(400);
});

test("a held run needs you, and an issue with a PR has no card of its own", () => {
  const sha = "abcdef";
  const runs = [{ workflowName: "Check", status: "completed", conclusion: "action_required", displayTitle: "held",
    url: "run", headSha: sha }];
  const b = sort([issue("linked", "In progress")],
    [pr("held", { codex: "ok", ci: "EXPECTED", closes: [{ number: 2, title: "linked", url: "i" }] })], runs);
  expect(b.you.map((e) => e.item.title)).toEqual(["held"]); // no card for the issue, and no failed-run card
  const e = b.you[0];
  expect(e.why).toBe("Approve the CI run");
  expect(e.steps[0]).toMatchObject({ name: "CI", state: "warn", url: "run", ask: "/approve" });
});

// A diff that changes one file: the given lines, added.
const diff = (file: string, ...added: string[]) =>
  `diff --git a/${file} b/${file}\n--- a/${file}\n+++ b/${file}\n@@ -1 +1 @@\n${added.map((l) => `+${l}`).join("\n")}\n`;

test("risk reads paths and added code", () => {
  expect(risk(diff("crates/modules/src/battery/mod.rs", "let x = 1;"))).toEqual({ level: "low", why: [] });
  expect(risk(diff("crates/core/src/shell.rs", "Command::new(\"x\")"))).toEqual(
    { level: "medium", why: ["core", "runs programs"] });
  // High reasons come first, whatever their order in the diff.
  expect(risk(diff("crates/core/src/x.rs", "a") + diff(".github/workflows/check.yml", "b"))).toEqual(
    { level: "high", why: ["CI", "core"] });
  expect(risk(diff("crates/lock/src/lib.rs", "a")).level).toBe("high");
  // Only added code counts, and the "+++" header is not a line.
  expect(risk(diff("a.rs").replace("@@ -1 +1 @@\n", "@@ -1 +1 @@\n-unsafe { x }\n")).why).toEqual([]);
  expect(risk(diff("a.md", "unsafe")).why).toEqual([]);
  expect(risk(diff("a.rs", ...Array(501).fill("x"))).why).toEqual(["501 lines"]);
});

test("risk skips the plugin entry point, but not other unsafe code", () => {
  const entry = ["#[unsafe(no_mangle)]", 'pub unsafe extern "C" fn peas_register_types(module: *mut c_void) {', "    unsafe {"];
  expect(risk(diff("plugins/x/src/lib.rs", ...entry)).why).toEqual([]);
  expect(risk(diff("plugins/x/src/lib.rs", "        unsafe { root.set_data(1) };")).why).toEqual(["unsafe code"]);
  expect(risk(diff("crates/modules/src/lib.rs", ...entry)).why).toEqual(["unsafe code"]);
});
