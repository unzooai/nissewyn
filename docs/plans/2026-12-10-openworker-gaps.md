# Closing the gaps to OpenWorker (plan)

2026-12-10. Based on OpenWorker at `0c3de6c` (2026-12-09). The July analysis in
[`../openworker-reference-analysis.md`](../openworker-reference-analysis.md) is
outdated; this plan replaces its roadmap.

## Rule

Build only what agents can't get in their own apps, on what we already have:
the unterm runtime, Unzoo Browser, the agent CLIs people pay for, and MCP. No
own agent engine, no harness SDK, no 40 hand-written integrations.

## Where we stand

We lead on: a browser with the person's real sign-ins and per-agent identity,
hand-over to a person, terminals that persist, the person's own agent CLIs,
triggers beyond schedules (web page, folder, mail, calendar), phone, plugins,
our tools offered over MCP, enterprise self-hosting with SSO.

OpenWorker leads on: typed connectors (40), execution sandboxes (OpenShell,
macOS sandbox, hidden Windows account + WFP), hard floors and a reviewer
circuit breaker, installable specialist roles and teams, remote machines,
Slack delegation, local voice, user memory page, usage page, signed and
auto-updating macOS app, user guides.

## Decisions (2026-12-10)

- Remote machines come to the personal edition, for a machine the person owns.
  Nothing passes through our servers. Enterprise keeps central policy,
  multi-user and SSO.
- Connectors start with personal tokens / API keys. No OAuth relay; local
  loopback OAuth (PKCE) later, where a provider allows it. *(Done 2026-12-26,
  see `docs/connector-sign-in.md`.)*

## Phase 1 — connectors and governance (weeks 1–3)

1. **Connectors as a curated MCP catalog.** A connector is an MCP server plus a
   secret kept in the system credential store. Governed agents mount
   `unterm-cli connector-stdio <id>`, which reads the secret and either bridges
   to the provider's remote MCP (adding the `Authorization` header) or starts a
   local server with the secret in its environment. The secret never appears
   in an agent's configuration, arguments or prompt. Each tool has a risk word;
   read tools run, everything else asks (standing rules apply).
   First set: GitHub, Linear, Stripe, Notion, Jira/Confluence, custom MCP.
   Gmail/Calendar/Drive/Slack follow with loopback OAuth.
   *Done when:* a fresh install connects GitHub in under a minute and a task
   "summarize this week's PRs in X" works with no token passing an agent.
2. **Governance ladder.** Hard floors that ask in every mode; a reviewer circuit
   breaker (N overrules in a row → back to the person); a Permissions page
   listing standing rules with their origin and a revoke button; approval
   provenance on every audit record.

## Phase 2 — sandbox and role packs (weeks 4–6)

3. **Sandbox for agent terminals.** Windows first: agent PTYs start as a hidden
   low-privilege local account that sees only the task's folders, with a WFP
   network allow list. Browser sign-ins and keys stay outside. Later macOS
   (built-in sandbox) and Linux (bubblewrap). Per task, default on for
   automations.
4. **Role packs.** A helper as an installable folder: instructions, skills,
   connectors, browser identity, autonomy, preferred agent. Install from
   GitHub/ZIP/folder with a permission review. First party: Code reviewer,
   Research analyst, Inbox triage, Content publisher, X operator.

## Phase 3 — reach (weeks 7–9)

5. **Delegation from chat apps** without our servers: Telegram (long polling),
   Slack (Socket Mode), Feishu (long connection). Approvals as buttons, result
   back in the thread.
6. **Remote machines** for the person's own Linux box: headless runtime, paired
   like the phone (Tailscale or outbound), keys sent encrypted to that machine.

## Phase 4 — polish and distribution (weeks 10–12)

- Local voice input (whisper.cpp), Memory page, usage and cost page, worktree
  per code task (done for Dev maintenance, see `docs/dev-maintenance.md`), automation templates, keep-awake.
- macOS signing and notarization, Tauri auto-updater, Windows signing.
- About 15 user guides with screenshots, English first.

## Not doing

Harness SDK / developer platform; hand-written integrations beyond the
catalog; our own agent engine.
