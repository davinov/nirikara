import { expect, test } from "bun:test";
import { AGENT, CODEX, TEST_MARK, handle, sort } from "./factory.ts";

function pr(title: string, { codex = "", ci = "SUCCESS", test = "", seen = "abc", asked = "" } = {}) {
  const comments: any[] = [];
  if (codex) {
    const state = { code_review: { status: "completed", has_unresolved_findings: codex === "remarks", commit_sha: seen } };
    comments.push({ author: { login: CODEX }, body: `x <!-- codex-review-state:v1 ${JSON.stringify(state)} -->`, url: "u",
      createdAt: "2026-01-01T10:00:00Z", updatedAt: "2026-01-01T10:00:00Z" });
  }
  if (test) comments.push({ author: { login: AGENT }, body: `${TEST_MARK}\nok\nResult: ${test}`, url: "t" });
  if (asked) {
    comments.push({ author: { login: "me", __typename: "User" }, body: "@codex review", createdAt: asked });
    // Ignored by Codex, and so by the page.
    comments.push({ author: { login: "github-actions", __typename: "Bot" }, body: "@codex review",
      createdAt: "2026-01-01T11:00:00Z" });
  }
  return { number: 1, title, url: "", isDraft: false, closingIssuesReferences: { nodes: [] },
    headRefOid: "abcdef", reviewThreads: { nodes: [] },
    comments: { nodes: comments }, commits: { nodes: [{ commit: { statusCheckRollup: { state: ci } } }] } };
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
      pr("old", { codex: "ok", seen: "123" })],
    runs);
  const where: Record<string, [string, string]> = {};
  const ask = new Set<string>();
  for (const [k, es] of Object.entries(b)) {
    for (const e of es) {
      where[e.item.title] = [k, e.why];
      if (e.ask) ask.add(e.item.title);
    }
  }
  expect(where.busy).toEqual(["running", "Implement"]);
  expect(where.q).toEqual(["you", "Agent asks a question"]);
  expect(where.stuck[0]).toBe("you");
  expect(where.done).toEqual(["you", "In review, but no open PR"]);
  expect(where.ready[0]).toBe("you");
  expect(where["no codex"]).toEqual(["you", "Ask for a review"]);
  expect(where.asked).toEqual(["bots", "Review in progress"]);
  expect(where.answered[0]).toBe("you");
  expect(ask).toEqual(new Set(["no codex", "old"])); // Codex's review of "old" is for an older commit
  expect(where.ci).toEqual(["bots", "CI is running"]);
  expect(where.x).toBeUndefined(); // the newer run passed
});

test("ask-codex refuses posts from other pages", async () => {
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
});
