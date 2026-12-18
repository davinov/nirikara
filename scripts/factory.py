#!/usr/bin/env python3
"""A local page that shows the software factory: what needs you, what runs now, what waits on bots.

It reads GitHub with your own `gh` login, so no token goes to the browser.
The page reloads itself every minute.
Codex only reviews the PRs of team members on its own, not the agent's. So the page has an
"Ask for a review" button: it posts "@codex review" as you, and Codex accepts that.

    scripts/factory.py          # then open http://localhost:8765
    scripts/factory.py 9000     # another port
    scripts/factory.py --test   # check the sorting rules
"""

import html
import json
import re
import subprocess
import sys
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

REPO = "davinov/nirikara"
AGENT = "claude"
CODEX = "chatgpt-codex-connector"
TEST_MARK = "<!-- nirikara-test -->"

QUERY = """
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
"""


def gh(*args):
    return json.loads(subprocess.run(["gh", *args], check=True, capture_output=True, text=True).stdout)


def fetch():
    owner, name = REPO.split("/")
    repo = gh("api", "graphql", "-f", f"query={QUERY}", "-F", f"owner={owner}", "-F", f"name={name}")["data"]["repository"]
    runs = gh("run", "list", "-R", REPO, "--limit", "40",
              "--json", "workflowName,status,conclusion,displayTitle,url,startedAt,updatedAt")
    return repo["issues"]["nodes"], repo["pullRequests"]["nodes"], runs


def codex_state(pr):
    """Codex's own state, from the JSON it hides in its summary comment, and when it last changed."""
    for c in reversed(pr["comments"]["nodes"]):
        if (c["author"] or {}).get("login") == CODEX:
            m = re.search(r"codex-review-state:v1 (\{.*?\}) -->", c["body"])
            if m:
                # Link to Codex's last comment: its newest review receipt.
                last = [d for d in pr["comments"]["nodes"] if (d["author"] or {}).get("login") == CODEX][-1]
                return {**json.loads(m.group(1))["code_review"], "at": c["updatedAt"], "url": last["url"]}
    return None


def open_thread(pr):
    """The link to the first open Codex thread."""
    for t in pr["reviewThreads"]["nodes"]:
        first = (t["comments"]["nodes"] or [{}])[0]
        if not t["isResolved"] and (first.get("author") or {}).get("login") == CODEX:
            return first["url"]
    return None


def asked_codex(pr, codex):
    """True when a person asked "@codex review" after Codex's last answer. Codex ignores bots."""
    asks = [c["createdAt"] for c in pr["comments"]["nodes"]
            if c["body"].strip().startswith("@codex review") and (c["author"] or {}).get("__typename") == "User"]
    return bool(asks) and (not codex or max(asks) > codex["at"])


def test_result(pr):
    for c in reversed(pr["comments"]["nodes"]):
        if c["body"].startswith(TEST_MARK):
            m = re.search(r"^\**Result:\** *(pass|fail)", c["body"], re.I | re.M)
            return (m.group(1).lower() if m else "?"), c["url"]
    return None, None


def sort(issues, prs, runs):
    """Put each open item in one bucket: "you", "running" or "bots". Returns the buckets."""
    active = {}
    for r in runs:
        if r["status"] in ("in_progress", "queued", "waiting", "pending"):
            active.setdefault(r["displayTitle"], r)
    buckets = {"you": [], "running": [], "bots": []}

    def add(bucket, kind, item, why, tone="", run=None, tags=(), ask=False):
        buckets[bucket].append({"kind": kind, "item": item, "why": why, "tone": tone, "run": run, "tags": list(tags),
                                "ask": ask})

    in_pr = set()
    for pr in prs:
        closes = pr["closingIssuesReferences"]["nodes"]
        in_pr.update(i["number"] for i in closes)
        run = next((active[t] for t in [pr["title"], *(i["title"] for i in closes)] if t in active), None)
        ci = ((pr["commits"]["nodes"] or [{}])[0].get("commit") or {}).get("statusCheckRollup") or {}
        codex, (test, test_url) = codex_state(pr), test_result(pr)
        if run:
            add("running", "PR", pr, run["workflowName"], run=run)
        elif ci.get("state") in ("PENDING", "EXPECTED"):
            add("bots", "PR", pr, "CI is running")
        elif asked_codex(pr, codex) or (codex and codex["status"] != "completed"):
            add("bots", "PR", pr, "Review in progress")
        elif not codex:
            add("you", "PR", pr, "Ask for a review", "warn", ask=True)
        else:
            # Codex reviews your pushes on its own, but not the agent's.
            old = not pr["headRefOid"].startswith(codex["commit_sha"] or "-")
            tags = []
            if ci.get("state") in ("FAILURE", "ERROR"):
                tags.append(("CI fails", "bad"))
            if old:
                tags.append(("Review stale", "warn", codex["url"]))
            elif codex["has_unresolved_findings"]:
                tags.append(("Changes requested", "warn", open_thread(pr) or codex["url"]))
            else:
                tags.append(("Review passed", "good", codex["url"]))
            if test:
                tags.append((f"Test {test}", "good" if test == "pass" else "bad", test_url))
            if pr["isDraft"]:
                tags.append(("Draft", ""))
            add("you", "PR", pr, "Review and merge", tags=tags, ask=old)

    for issue in issues:
        status = (issue["status"] or {}).get("name")
        run = active.get(issue["title"])
        last = (issue["comments"]["nodes"] or [None])[0]
        said = last["body"].lstrip("*_ ") if last and (last["author"] or {}).get("login") == AGENT else ""
        if run:
            add("running", "Issue", issue, {"Backlog": "Triage"}.get(status, "Implement"), run=run)
        elif status == "Draft":
            add("you", "Issue", issue, "New idea: judge it")
        elif status == "Backlog":
            if said.startswith("Question:"):
                add("you", "Issue", issue, "Agent asks a question", "warn")
            elif said.startswith("Waiting for your decision:"):
                add("you", "Issue", issue, "Plan ready: move to Todo to start", "good")
            else:
                add("you", "Issue", issue, "Not triaged")
        elif status in ("Todo", "In progress"):
            add("you", "Issue", issue, f"{status}, but no agent runs", "bad")
        elif status == "In review" and issue["number"] not in in_pr:
            add("you", "Issue", issue, "In review, but no open PR", "bad")
        elif status not in ("In review", "Done"):
            add("you", "Issue", issue, "No status")

    # A failed run needs you, unless a newer run of the same workflow and title came after it.
    seen = set()
    for r in runs:
        key = (r["workflowName"], r["displayTitle"])
        if r["conclusion"] == "skipped" or key in seen:
            continue
        seen.add(key)
        if r["conclusion"] in ("failure", "timed_out", "startup_failure"):
            add("you", "Run", {"title": r["displayTitle"], "url": r["url"], "number": None},
                f"{r['workflowName']} run failed", "bad")
    return buckets


def ago(stamp):
    s = int((datetime.now(timezone.utc) - datetime.fromisoformat(stamp.replace("Z", "+00:00"))).total_seconds())
    return f"{s // 60} min ago" if s < 3600 else f"{s // 3600} h ago" if s < 86400 else f"{s // 86400} d ago"


def card(e):
    it = e["item"]
    num = f"#{it['number']} " if it.get("number") else ""
    pills = [(e["why"], e["tone"])] + e.get("tags", [])
    if e.get("run"):
        pills = [(f"{e['why']} · since {ago(e['run']['startedAt'])}", "accent", e["run"]["url"])]
    pill_html = "".join(f'<a class="pill {p[1]}" href="{html.escape(p[2])}" target="_blank">{html.escape(p[0])}</a>'
                        if len(p) > 2 and p[2] else f'<span class="pill {p[1]}">{html.escape(p[0])}</span>' for p in pills)
    link = it["url"]
    ask = (f'<form method="post" action="/ask-codex"><input type="hidden" name="pr" value="{it["number"]}">'
           '<button>Ask for a review</button></form>') if e.get("ask") else ""
    return (f'<div class="card"><a href="{html.escape(link)}" target="_blank">'
            f'<span class="kind">{e["kind"]} {num}</span>{html.escape(it["title"])}</a><div>{pill_html}</div>{ask}</div>')


def page():
    try:
        issues, prs, runs = fetch()
    except (subprocess.CalledProcessError, KeyError) as err:
        return f"<p>Could not read GitHub: {html.escape(str(getattr(err, 'stderr', err)))}</p>"
    b = sort(issues, prs, runs)
    cols = [("Needs you", "you"), ("Running now", "running"), ("Waiting on bots", "bots")]
    body = "".join(
        f'<section><h2>{title} <span class="count">{len(b[k])}</span></h2>'
        + ("".join(card(e) for e in b[k]) or '<p class="empty">Nothing</p>') + "</section>"
        for title, k in cols)
    recent = [r for r in runs if r["status"] == "completed" and r["conclusion"] != "skipped"][:10]
    rows = "".join(
        f'<li><a href="{html.escape(r["url"])}" target="_blank">'
        f'<span class="pill {"good" if r["conclusion"] == "success" else "bad"}">{r["conclusion"]}</span> '
        f'{html.escape(r["workflowName"])}: {html.escape(r["displayTitle"])}</a>'
        f'<span class="when">{ago(r["updatedAt"])}</span></li>' for r in recent)
    you = len(b["you"])
    return (f"<title>{f'({you}) ' if you else ''}Factory</title>"
            f'<main>{body}</main><h2 class="recent">Recent runs</h2><ul>{rows}</ul>'
            f'<p class="when">Updated {datetime.now().strftime("%H:%M:%S")}</p>')


STYLE = """
:root { color-scheme: light dark; --bg: #fafafb; --card: #fff; --fg: #222226; --dim: #0007; --line: #0001;
  --accent: #3584e4; --good: #2ec27e; --warn: #e5a50a; --bad: #e01b24; }
@media (prefers-color-scheme: dark) { :root { --bg: #222226; --card: #2e2e32; --fg: #fff; --dim: #fff9; --line: #fff1; } }
body { margin: 0 auto; max-width: 1200px; padding: 24px; font: 15px system-ui, sans-serif; background: var(--bg); color: var(--fg); }
main { display: grid; grid-template-columns: repeat(3, 1fr); gap: 18px; align-items: start; }
@media (max-width: 800px) { main { grid-template-columns: 1fr; } }
h2 { font-size: 15px; margin: 0 0 10px; }
.count { color: var(--dim); font-weight: normal; }
.card { background: var(--card); border-radius: 12px; padding: 12px 14px; margin-bottom: 8px;
  box-shadow: 0 0 0 1px var(--line), 0 1px 3px var(--line); }
.card:hover { box-shadow: 0 0 0 2px var(--accent); }
.card a { color: inherit; text-decoration: none; }
button { margin-top: 10px; font: inherit; font-weight: 600; border: 0; border-radius: 99px; padding: 5px 14px;
  background: var(--accent); color: #fff; cursor: pointer; }
.kind { color: var(--dim); font-size: 13px; }
.pill { display: inline-block; font-size: 12px; font-weight: 600; border-radius: 99px; padding: 2px 9px; margin: 8px 6px 0 0;
  background: var(--line); }
a.pill { color: inherit; text-decoration: none; }
a.pill:hover { text-decoration: underline; }
.pill.accent { background: color-mix(in srgb, var(--accent) 22%, transparent); }
.pill.good { background: color-mix(in srgb, var(--good) 22%, transparent); }
.pill.warn { background: color-mix(in srgb, var(--warn) 25%, transparent); }
.pill.bad { background: color-mix(in srgb, var(--bad) 22%, transparent); }
.empty, .when { color: var(--dim); font-size: 13px; }
.recent { margin-top: 28px; }
ul { list-style: none; padding: 0; margin: 0; }
li { display: flex; justify-content: space-between; padding: 6px 0; border-bottom: 1px solid var(--line); }
li a { color: inherit; text-decoration: none; }
li .pill { margin: 0 6px 0 0; }
"""


class Handler(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path != "/":
            self.send_error(404)
            return
        out = (f'<!DOCTYPE html><meta charset="utf-8"><meta http-equiv="refresh" content="60">'
               f"<style>{STYLE}</style>{page()}").encode()
        self.send_response(200)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.end_headers()
        self.wfile.write(out)

    def do_POST(self):
        # Another website could post here from your browser: accept only this page's own forms.
        host = self.headers.get("Host", "")
        if self.path != "/ask-codex" or self.headers.get("Origin") != f"http://{host}" or \
                host.split(":")[0] not in ("localhost", "127.0.0.1"):
            self.send_error(403)
            return
        form = parse_qs(self.rfile.read(int(self.headers.get("Content-Length") or 0)).decode())
        pr = form.get("pr", [""])[0]
        if not pr.isdigit():
            self.send_error(400)
            return
        subprocess.run(["gh", "pr", "comment", pr, "-R", REPO, "--body", "@codex review"], check=False)
        self.send_response(303)
        self.send_header("Location", "/")
        self.end_headers()

    def log_message(self, *_):
        pass


def test():
    def pr(title, codex=None, ci="SUCCESS", test=None, seen="abc", asked=None):
        comments = []
        if codex:
            state = {"code_review": {"status": "completed", "has_unresolved_findings": codex == "remarks", "commit_sha": seen}}
            comments.append({"author": {"login": CODEX}, "body": f"x <!-- codex-review-state:v1 {json.dumps(state)} -->", "url": "u",
                             "createdAt": "2026-01-01T10:00:00Z", "updatedAt": "2026-01-01T10:00:00Z"})
        if test:
            comments.append({"author": {"login": AGENT}, "body": f"{TEST_MARK}\nok\nResult: {test}", "url": "t"})
        if asked:
            comments.append({"author": {"login": "me", "__typename": "User"}, "body": "@codex review", "createdAt": asked})
            comments.append({"author": {"login": "github-actions", "__typename": "Bot"}, "body": "@codex review",
                             "createdAt": "2026-01-01T11:00:00Z"})  # ignored by Codex, and so by the page
        return {"number": 1, "title": title, "url": "", "isDraft": False, "closingIssuesReferences": {"nodes": []},
                "headRefOid": "abcdef", "reviewThreads": {"nodes": []},
                "comments": {"nodes": comments}, "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": ci}}}]}}

    def issue(title, status, said=None):
        nodes = [{"author": {"login": AGENT}, "body": said}] if said else []
        return {"number": 2, "title": title, "url": "", "status": {"name": status}, "comments": {"nodes": nodes}}

    runs = [{"workflowName": "Agent", "status": "in_progress", "conclusion": "", "displayTitle": "busy", "url": "", "updatedAt": ""},
            {"workflowName": "Check", "status": "completed", "conclusion": "success", "displayTitle": "x", "url": "", "updatedAt": ""},
            {"workflowName": "Check", "status": "completed", "conclusion": "failure", "displayTitle": "x", "url": "", "updatedAt": ""}]
    b = sort([issue("busy", "Todo"), issue("q", "Backlog", "**Question:** which one?"), issue("stuck", "In progress"),
              issue("done", "In review")],
             [pr("ready", codex="ok", test="pass"), pr("no codex"), pr("ci", codex="ok", ci="PENDING"),
              pr("asked", asked="2026-01-01T09:00:00Z"), pr("answered", codex="ok", asked="2026-01-01T09:00:00Z"),
              pr("old", codex="ok", seen="123")], runs)
    where = {e["item"]["title"]: (k, e["why"]) for k, es in b.items() for e in es}
    ask = {e["item"]["title"] for es in b.values() for e in es if e["ask"]}
    assert where["busy"] == ("running", "Implement"), where
    assert where["q"] == ("you", "Agent asks a question"), where
    assert where["stuck"][0] == "you" and "done" in where and where["done"][1] == "In review, but no open PR", where
    assert where["ready"][0] == "you" and where["no codex"] == ("you", "Ask for a review"), where
    assert where["asked"] == ("bots", "Review in progress") and where["answered"][0] == "you", where
    assert ask == {"no codex", "old"}, ask  # Codex's review of "old" is for an older commit
    assert where["ci"] == ("bots", "CI is running") and "x" not in where, where  # the newer run passed
    print("ok")


if __name__ == "__main__":
    if sys.argv[1:] == ["--test"]:
        test()
        sys.exit()
    port = int(sys.argv[1]) if sys.argv[1:] else 8765
    print(f"Factory: http://localhost:{port}")
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
