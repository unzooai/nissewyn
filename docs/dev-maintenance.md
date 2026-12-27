# Dev maintenance (开发维护)

A built-in page (sidebar, next to Plugins) that looks after code projects:
develop together with an agent in a conversation, and next to that collect feedback, sort it into a list, let an agent do what the person picks,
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
3. **Sort**: an agent merges duplicates and writes the list. The list is then
   compared with the code (below), so finished work doesn't stand in it.
4. **Pick**: the person starts items by hand, or lets the schedule start what they vouched for (below).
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

## Developing together

The box at the top of a project is a conversation with a developer agent. It has its
own copy of the project, reads and changes the code there, runs tests, answers, and
remembers what was said. Ask about the code, discuss an approach, have it changed.

- The person's words go to it as they are. It doesn't wait for other work, and other
  work doesn't wait for it.
- Something said while it works is handed over when that turn ends. The same goes for
  any item being worked on ("Add something…").
- What it changes stays in the copy. The person looks at the changes and has a draft
  PR made of them, with a title and description they see first. The checks before a
  push are the same as for any item.
- While nothing is changed in the copy, it follows the newest code.
- "New topic" starts another conversation. One with changes stays in the list.

A small agent without tools reads each message first, to tell what is for the developer
from what is about the list: how things are, start, stop, do first, drop, collect, check,
or queue a separate piece of work. When it can't tell or can't run, the developer gets
the message.

- Starting an item that came from feedback, and dismissing any item, shows a
  button and waits for a yes.
- Pushing a held change, merging, releasing and settings are not in the set.

## What is already done

After every collecting or pasting, the list and the open issues are compared with the
newest code of the base branch, before anything starts by itself. It can be switched off
in the project's settings, and run by hand with "Check against the code".

- **How**: an agent without tools reads the issue or item and says what to search for
  and which files to open, three rounds at most. Plain code looks that up, leaving
  out files and lines that hold keys. The agent then answers point by point, with a
  line copied from a file. A point whose line isn't in that file doesn't count, and
  something is done only when every point counts.
- **What is judged**: an item that is all there is to its issues goes with the issue.
  Items from pasted chat, and items split from one large issue, are judged by
  themselves; the large issue follows once none of its items is left.
- **In the list**: what is done moves to "Ready to wrap up" and isn't started by the
  schedule. The person confirms, or puts it back. The rest says how far the code is.
- **Closed on GitHub**: items whose issues are all closed are over. An issue opened
  again puts them back.
- **PRs**: no agent. Listed when merging would change nothing, the issues it closes
  are closed, it conflicts with the base, or nothing happened for 30 days.
- **Closing an issue**: the person sees the comment first and can change it. If something
  changed on GitHub since the check, it has to be checked again. In the settings,
  finished issues can be labelled `implemented`, or closed, automatically; only
  issues the connected account wrote are closed, others get the label. PRs are never
  closed automatically.

Issues being worked on here are skipped. By hand, everything that changed or that the
code moved past is judged. Otherwise at most 10 items and 10 issues each time, and again
only when their words changed, a commit names the issue, or a week has passed. The
verdict is a model's: a matching line shows the code exists, not that it works.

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
