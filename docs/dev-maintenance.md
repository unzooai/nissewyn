# Dev maintenance (开发维护)

A built-in page (sidebar, next to Plugins) that looks after code projects:
collect feedback, sort it into a list, let an agent do what the person picks,
open a draft PR. Any number of projects can run side by side.

Code: `unterm/unterm-settings/src/dev_work.rs` (state, queue, git, GitHub),
`app/dev-view.tsx`, `app/lib/dev-work.ts`. State: `dev_work.json` and `dev/`
in the runtime's state folder.

## How it works

1. **Add a project**: choose a folder on this computer (its GitHub repository is
   recognized from `origin`), or give a GitHub address and a place to download to.
   Git must be installed.
2. **Collect**: on a schedule or by hand. Open GitHub issues with their
   comments, plus chat text pasted in. Open PRs are listed for reference.
3. **Sort**: an agent merges duplicates and writes the list.
4. **Pick**: nothing is worked on until the person starts it.
5. **Work**: each item gets its own branch and git worktree under the state
   folder. The person's folder is not touched. Default limits: 2 items at once
   overall, 1 per project.
6. **Check**: the project's test command runs, the change is committed and
   pushed, and a draft PR is opened. After review the person merges it on GitHub.

## Limits on what agents can do

- Feedback is untrusted. The agent that sorts it runs with no tools, no MCP
  servers and no access to the project; only its text is used.
- The working agent goes through the same confirmations as any task, capped at
  "balanced" autonomy.
- Pushing stops and waits for the person when tests fail, nothing changed, more
  files than usual changed, build/release/permission files changed, or something
  looks like a secret.
- It never merges, releases, opens a non-draft PR or replies to users.
- Git runs without the repository's hooks. That includes Git LFS's `pre-push`:
  new LFS files are not uploaded.

## Feedback sources

| Source | State |
| --- | --- |
| GitHub issues | works; private repositories and draft PRs need the GitHub connector |
| Pasted chat (WeChat groups and others) | works |
| DingTalk | next |
| WeChat / WeCom | later |

Personal WeChat has no official way for a program to read group chats, and
driving its client risks the account being banned. Hence the paste box.
