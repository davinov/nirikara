#!/bin/sh
# Review a PR with Codex on this machine, with your own ChatGPT sign-in, then post the
# review as you if you agree. A second opinion from another model on the agent's PRs.
# Not in CI: OpenAI's guide says not to use a ChatGPT sign-in there on a public repository.
# Usage: scripts/codex-review.sh <PR number>
set -eu
pr=${1:?usage: scripts/codex-review.sh <PR number>}
root=$(cd "$(dirname "$0")/.." && pwd)
dir=$(mktemp -d)
cleanup() {
    git -C "$root" worktree remove --force "$dir/src" 2>/dev/null || true
    rm -rf "$dir"
}
trap cleanup EXIT

# A worktree of its own: your checkout is not touched.
git -C "$root" fetch -q origin main
git -C "$root" fetch -q origin "pull/$pr/head"
git -C "$root" worktree add -q --detach "$dir/src" FETCH_HEAD

# Codex runs read-only, so it gets the issue here.
for n in $(gh pr view "$pr" --json closingIssuesReferences -q '.closingIssuesReferences[].number'); do
    gh issue view "$n"
done >"$dir/issue.md"

codex exec --sandbox read-only --ephemeral --cd "$dir/src" --output-last-message "$dir/review.md" "
Review the change on this branch: \`git diff origin/main...HEAD\`. Another agent wrote it.
The issue it closes is in $dir/issue.md (empty if it closes none).
Read AGENTS.md: it has the project's rules. Read the code around the diff.
Check that the diff does what the issue asks and nothing more, that it is correct, and that it follows AGENTS.md.
Do not build or run anything: CI and another reviewer already ran the checks.
Write the review in Markdown: what is wrong, with file:line, in short and plain sentences.
End with one line: \"Verdict: pass\", \"Verdict: changes needed\" or \"Verdict: unsure\". When in doubt, say unsure." >/dev/null

echo "----- Codex review of PR #$pr -----"
cat "$dir/review.md"
echo "-----"

flag=--comment
grep -qi 'Verdict:\*\* *changes needed\|Verdict: *changes needed' "$dir/review.md" && flag=--request-changes
printf 'Post it on PR #%s as you (%s)? [y/N] ' "$pr" "$flag"
read -r answer </dev/tty || answer=
case $answer in
y | Y)
    { echo "_Review by Codex, run and posted by the repository owner._"; echo; cat "$dir/review.md"; } >"$dir/body.md"
    gh pr review "$pr" "$flag" --body-file "$dir/body.md"
    ;;
*) echo "Not posted." ;;
esac
