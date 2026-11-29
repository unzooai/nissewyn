# Xtools

An Nissewyn plugin that runs one X account for growth, for any niche.

- **Learns the account.** Reads the profile and recent posts: voice, what performed, when.
- **Proposes a playbook.** Content pillars, keywords, accounts to watch. You can edit all of it.
- **Posts.** Originals in the account's voice, spread over the hours its audience is awake. Formats: single, thread, long post. Optionally links to what you promote.
- **Front row.** When a watched account posts, it replies early with something concrete.
- **Readers first.** Answers questions in mentions and likes thanks.
- **Sessions.** Acts in bursts the way a person checks X, at a person's pace, within daily caps. New accounts warm up gradually.
- **Warms up new accounts.** An account under 500 followers or half a year old starts the way a person new to X does: first it only reads and likes a little, then it starts talking (one post a day, a few replies and follows), then the daily limits rise to full. 14 days by default.
- **Shows the numbers.** Followers over time, what it did each day, and which pillars, formats, posting hours and reply targets earn views.
- **Stops at the first obstacle.** Before every page, read and click it checks whether it is stopped, so nothing gets past a stop: not the clock, not the Run button, not an AI's call. If an action fails, or the browser fails, it stops at once: for 2 hours the first time in a day, and until the next day if it happens again. It recognizes these signs from X: a check that a person is there (captcha), "this looks automated" or "suspicious activity", a rate limit, and a locked or signed-out account. Each one stops it for longer, and some also slow it down for days. Running a job on X by hand also waits 10 minutes after the last time it opened X.
- **Says whether it is running.** The top of its page always shows one of: running, working on something, waiting for the browser, paused, stopped and why. It also shows what comes next.
- **Learns weekly.** Pillars that earn more engagement get written more. Every change appears in the weekly report.

Design and reasoning: [docs/research/plugins/x-growth.md](../../docs/research/plugins/x-growth.md).

## Use it in Nissewyn

1. **Add the plugin.** Go to **Plugins › Add** and enter this folder.
2. **Set it up.** In **Settings**:
   - **X account:** the browser identity signed in to X.
   - **Writer:** an agent and model.
   - **Your audience's time zones.**
   - **Automation:** each kind is `auto`, `approve` or `off`.
3. **Turn it on.** On its page, say who you are, who you want to reach and your goal. It reads the account and writes the playbook.

Automation defaults to `auto`. X's automation rules do not allow automated replies, follows or likes driven by keyword search or done in bulk. If the account is limited or suspended, that is on the account owner. Anything can be switched to `approve`, so it waits in the queue until you approve it.

## How it works

| Part | File |
|---|---|
| X pages: read timelines, mentions, search and profiles; post, thread, reply, quote, like, follow; account health | `xt/x.py` |
| The Unzoo browser: one tab of its own in the bound profile | `xt/browser.py` |
| Writing with the bound agent's CLI (tools off, text only) | `xt/writer.py` |
| Learning the account, the playbook | `xt/playbook.py` |
| Daily work: plan, radar, front row, mentions, quotes, follows, sessions, measure, learn | `xt/engine.py` |
| When things run | `xt/scheduler.py` |
| Control page and its API | `server.py`, `web/index.html` |
| Tools for agents in conversations | `mcp_server.py` |

Data lives in one SQLite file in the plugin's data folder and stays on this computer. Standard-library Python only.

## Run it on its own

```
XTOOLS_PROFILE=<unzoo profile id> python server.py    # http://127.0.0.1:8792/
```

Set `XTOOLS_NO_SCHEDULER=1` to get only the page, with nothing running on a clock.
