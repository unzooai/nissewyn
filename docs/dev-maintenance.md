# Dev maintenance (开发维护)

A built-in page (sidebar, next to Plugins) that looks after code projects:
collect feedback, sort it into a list, let an agent do what the person picks,
open a draft PR. Any number of projects can run side by side.

Code: `unterm/unterm-settings/src/dev_work.rs` (state, queue, git, GitHub),
`dev_work/talk.rs` (talking to a project), `dev_work/tidy.rs` (what is already done),
`app/dev-view.tsx`, `app/dev-findings.tsx`, `app/lib/dev-work.ts`. State: `dev_work.json` and `dev/`
in the runtime's state folder.

## How it works

1. **Add a project**: choose a folder on this computer (its GitHub repository is
   recognized from `origin`), or give a GitHub address and a place to download to.
   Git must be installed.
2. **Collect**: on a schedule or by hand. Open GitHub issues with their
   comments, plus chat text pasted in. Open PRs are listed for reference.
3. **Sort**: an agent merges duplicates and writes the list.
4. **Pick**: the person starts items by hand, says what to do in the box on
   the project's page, or lets the schedule start what they vouched for (below).
5. **Work**: each item gets its own branch and git worktree under the state
   folder. The person's folder is not touched. Default limits: 2 items at once
   overall, 1 per project.
6. **Check**: the project's test command runs, the change is committed and
   pushed, and a draft PR is opened. After review the person merges it on GitHub.

## Which GitHub account

Reading issues, fetching, pushing and opening the PR all use one account: the one
the GitHub connector is signed in as, or another of the GitHub CLI's accounts
chosen in the project's settings. It needs write access to the repository. Git
gets the key through its environment for that one command; this computer's own git
credentials are used only when GitHub isn't connected, or when a pasted key was
refused.

## Starting by itself

Off by default, set per project: a time, and how many items at most each time.
GitHub is read first, then only these are started:

- issues the person wrote on GitHub after turning it on;
- issues the person put the chosen label on (default `agent`), whoever wrote them;
- items the person marked "Start on schedule" in the list.

"The person" is the account behind the GitHub connector; without it, only marked
items start. The label must have been put on by that account. An issue somebody
else edited or renamed (for labelled ones: after the label) is not taken; it goes
through the list like any other. Issues taken this way are used word for word,
with only the person's own comments, and no agent rewrites them in between.

## Talking to a project

The box takes plain words: ask for work, ask how things are, change the order,
add to an item. An agent without tools reads the message and the list, and
answers with actions from a fixed set.

- Work asked for is queued at once, and the agent doing it gets the person's own
  words. The reading agent can only point at them, not reword them.
- Starting an item that came from feedback, and dismissing any item, shows a
  button and waits for a yes.
- Pushing a held change, merging, releasing and settings are not in the set.
- The person's words go into the PR, as the page says.

## What is already done

"Check issues and PRs" compares what is open on GitHub with the newest code of
the base branch. It can also run after every scheduled collecting (off by default).

- **Issues**: an agent without tools reads the issue and says what to search for
  and which files to open, three rounds at most. Plain code looks that up, leaving
  out files and lines that hold keys. The agent then answers point by point, with a
  line copied from a file. A point whose line isn't in that file doesn't count, and
  an issue is done only when every point counts.
- **PRs**: no agent. Listed when merging would change nothing, the issues it closes
  are closed, it conflicts with the base, or nothing happened for 30 days.
- **Closing**: the person sees the comment first and can change it. If something
  changed on GitHub since the check, it has to be checked again. In the settings,
  finished issues can be labelled `implemented`, or closed, automatically; only
  issues the connected account wrote are closed, others get the label. PRs are never
  closed automatically.
- Listed items whose issues are closed on GitHub are over. An item whose issue is
  judged done isn't started by the schedule, unless the person says to keep it.

Issues being worked on here are skipped. By hand every open issue that changed, or
that the code moved past, is judged; after a scheduled collecting at most 10. Only
the 100 most recently updated issues and PRs are looked at. The verdict is a
model's: a matching line shows the code exists, not that it works.

## Limits on what agents can do

- Feedback is untrusted. The agent that sorts it runs with no tools, no MCP
  servers and no access to the project; only its text is used.
- The working agent goes through the same confirmations as any task, capped at
  "balanced" autonomy.
- Pushing stops and waits for the person when tests fail, nothing changed, more
  files than usual changed, build/release/permission files changed, or something
  looks like a secret.
- It never merges, releases or opens a non-draft PR. The only thing it writes to
  others is the comment on closing, above.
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
