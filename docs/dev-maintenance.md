# Development (软件开发)

A built-in page (sidebar, next to Plugins) that starts new software and looks after code projects:
develop together with an agent in a conversation, and next to that collect feedback, sort it into a list, let an agent do what the person picks,
open a draft PR. Any number of projects can run side by side.

Code: `unterm/unterm-settings/src/dev_work.rs` (state, queue, git, GitHub),
and in `dev_work/`: `talk.rs` (talking to a project), `tidy.rs` (what is already done),
`who.rs` (which agent), `check.rs` (everything before a push), `guard.rs` (keys and stray files),
`review.rs`, `verify.rs` (other computers), `goal.rs`, `profile.rs` (what kind of project),
`checklist.rs` (health and release gate), `release.rs`, `growth.rs`, `worker.rs` (when work may begin),
`ledger.rs` (what was used), `trace.rs` (records), `live.rs` (what goes on now), `guides.rs` (rules by kind of project).
Page: `app/dev-view.tsx`, `app/dev-live.tsx`, `app/dev-platform.tsx`, `app/dev-findings.tsx`, `app/lib/dev-work.ts`, `app/lib/dev-platform.ts`. State: `dev_work.json` and `dev/`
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
6. **Check**: before anything is committed, the change is scanned for keys and stray
   files; the tests and the project's other checks run; a second agent looks for mistakes;
   other computers verify it, if there are any. What fails goes back to the agent (twice by
   default) and is held for the person when the same problem comes back. Then it is committed,
   pushed and opened as a draft PR. After review the person merges it on GitHub.
   Where the project is set to keep going, and the person asked for it in their own words, a
   change whose tests pass goes back twice at most for what only the reviewer minds; after that
   the draft PR says what is not settled. What fails a test or looks like a key is held as before.

## Starting from nothing

New task → **Development**, or **Start from scratch** on the page. A few plain words are enough;
name, place and GitHub can be left alone (`dev_work/fresh.rs`).

- A folder is made (`Documents/Nissewyn/projects/…` by default, never over an existing one) with a
  git repository, a README holding the person's words, and one first commit.
- The words become a goal. The plan says what it will be built with and why, and the first step
  ends with something that starts. Nothing is written before the person agrees.
- The size limits are three times the usual during that goal. The test command is found once there is one; until then it is the one shown with the plan.
- The code stays on this computer. Finished work waits on its own branch until the person presses
  **Put into the project folder**: that merges it, and refuses when the folder has uncommitted
  changes or is on another branch. If it clashes with later work, the work is laid over the newest
  code and goes back to its agent to be settled.
- **Put on GitHub** (when starting, or later in the settings) makes a private repository and pushes the
  base branch. From then on finished work becomes a draft PR.

## Any one subscription is enough

Writing, reading feedback, planning and reviewing can each be done by Claude Code, Codex,
OpenCode, Google's `agy` or a model with an API key. With one of them, it does everything
(a review is then a fresh look by the same agent). With several, the next one goes on, in the
same working copy, when one is used up or signed out; it is tried again after half an hour.

- **Google**: a subscription is used only through the unmodified `agy`; its sign-in is not
  touched. Google's statements about unattended use differ, so it isn't used here until the
  person has read the note in the overview and agreed. A Gemini API key needs no such step.
- **Qwen, Kimi**: through OpenCode or an API key. Their own programs aren't used here, as no
  way to run them without tools has been verified.
- An agent reading what strangers wrote has no tools. If one uses a tool all the same, the
  session is ended and its answer thrown away.

## Watching it work

An item being worked on says in one line where it is ("Step 2 of 3 · Running the tests") and
since when. Opened, it shows what goes on, read about every second while it is open:

- while an agent writes: the last things it did and its terminal. This is for watching only;
  after **Take over**, the keys typed go to that terminal, until it is handed back;
- while tests and checks run: the command and what it prints. The output is read from
  the files the command writes to. A program that holds its output back until the end
  shows nothing before that; Python is told not to;
- after a check failed and the agent is at it again: that check's output.

Lines that look like errors are marked, and can be shown alone. That only helps to find them:
whether a check passed is decided by its exit code. An item held because its tests failed shows
that output right away. On the Terminals page, a terminal in an item's working copy is named
after the project and the item.

## Goals

A goal in plain words becomes a plan of steps, each with how it is shown to be done. Nothing
is changed until the person agrees, and commands in the plan are shown first. Each step has to
pass before the next begins. There is a limit on how often the agent goes out (12) and,
if set, on tokens.

## Ways in: MCP, command line, API

An option of each project, off by default. When ticked, whoever plans, writes or reviews is told
that a new feature has to be reachable there too, with a test. One that doesn't exist yet isn't
built on the side: give a goal for it.

## Health, releases, growth

- **Health** reads files and GitHub, and runs none of the project's commands. A check is
  required or a reminder. One can be waived with a reason, except committed keys.
- **Release**: the version is raised everywhere it is written, as a PR. After the merge the
  gate runs in a clean copy of that commit. The person types the version to begin (packages go
  into a draft release, with SHA256SUMS) and again to make it public. Stores and later steps are
  pressed one by one, and each can be tried again alone. Answers to issues are drafts until sent.
- **Growth** checks links and store text by plain code, and writes drafts. It posts nothing.
- **Outsiders' PRs** are read as text. Their code is never fetched, built or run.

## Letting others use it

After "done" comes one more button. What was made is built in a copy of its newest commit, its
tests are run, and files that are missing or look like keys stop it. Then:

- **A page** goes to the person's own Cloudflare account (Pages, free). Cloudflare's own tool,
  `wrangler`, signs in in the browser, keeps the sign-in and uploads; an exact version of it is
  fetched with `npx`, so Node.js is needed. Nothing passes through us. The person sees what
  others will see and presses **Make public**: that press is for this very build. A name that is already
  in their account is refused, so no other site is written over.
- **A program** becomes an installer or archive in `Documents/Nissewyn/packages`. It is not signed.
- **What needs a server** that keeps running is said to need one. That is not done yet.

`.nissewyn/ship.json` in the project says which it is, how it is built and what goes out. When it
isn't there and it isn't a plain page, an agent works it out as a piece of work like any other.

Once public, the address is opened every half hour; three failures in a row, with the internet
otherwise there, are told. A new version goes out at a press, or by itself if the person turned that on: only
with passing tests, and the version before comes back if the address stops opening. A version that was
turned back from is not put out again by itself. It can be taken offline, which deletes only the site
made here. What people say is pasted in, sorted, and picked by the person as always.

## When work begins by itself

Not while paused, on battery, with little free disk, with less than 2 GB of memory to be had, or
(if chosen) while the computer is in use. New work can be kept to certain hours, over midnight too;
what is already begun is then finished. Limits on tokens exist for an item, a project and all projects, per day. None of this
holds back what the person starts. A phone can pause automatic work and agree to a plan; held changes
are looked at on the computer.

## Not there yet

- Hosts other than Cloudflare Pages, own domains from the app (they can be added at Cloudflare), and
  software that needs a server.
- A signed registry of rules, and finding rules on GitHub: the rules that come with the app
  are the only ones used.
- Feeds only for watching similar products; pages that need a browser are named, not read.
- Screenshots on PRs.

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
- Each copy builds in itself, and its tests run what was built there. Two copies of one Rust
  project must not share a build folder: the files have the same names, and cargo then runs
  the other copy's tests and says they passed.
- What cargo built in a copy (gigabytes) is removed when its work is over: at once for a draft
  PR or a finished item, after two quiet hours for one that waits for the person. A finished
  item's copy goes after three days if nothing in it is unrecorded.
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
  files or lines than usual changed (60 and 1500 unless set otherwise; lock files and other
  generated files do not count as lines), build/release/permission files changed, or something
  looks like a secret. For a goal, each step adds its share.
- An agent may be at one item, or one step of a goal, for 120 minutes unless set otherwise.
  Waiting for the person and a sleeping computer do not count. When the time is up it is
  stopped, what it did stays in its copy, and the person says whether it goes on. A check
  that is running is let finish. What is developed in conversation has no such limit.
- While an agent is at work, the size of its change is looked at about once a minute. Past twice
  the limit above it is stopped in the same way. Sent on by the person from there, it may add
  one more share before it is stopped again.
- An item that stops says what was tried, what is in the way and what there is to decide: in
  the agent's own words if it gave them, otherwise from the records.
- It never merges or opens a non-draft PR, and releases only at the person's word. By itself
  the only thing it writes to others is the comment on closing, above.
- The repository's own commit hooks run (this can be switched off per project). Pushing runs
  without hooks. That includes Git LFS's `pre-push`: new LFS files are not uploaded.

## Feedback sources

| Source | State |
| --- | --- |
| GitHub issues | works; private repositories and draft PRs need the GitHub connector |
| Pasted chat (WeChat groups and others) | works |
| DingTalk | next |
| WeChat / WeCom | later |

Personal WeChat has no official way for a program to read group chats, and
driving its client risks the account being banned. Hence the paste box.
