import assert from "node:assert/strict";
import test from "node:test";
import { devErrorText, devNoteText, didText, findingText, groupFindings, groupItems, itemActions, needsYou } from "../.test-build/dev-work.mjs";

const item = (id, status, more = {}) => ({ id, status, updated_at: id, urgent: false, worktree: "", holds: [], ...more });

test("每一项只在一组里出现一次", () => {
  const statuses = ["listed", "queued", "working", "checking", "held", "branch", "pr", "failed", "dismissed", "done"];
  const items = statuses.map((status) => item(status, status));
  items.push(item("asks", "working", { waiting: true }), item("urgent", "listed", { urgent: true }));
  const groups = groupItems(items);
  const placed = Object.values(groups).flat().map((i) => i.id);
  assert.deepEqual([...placed].sort(), items.map((i) => i.id).sort());
  assert.ok(groups.attention.some((i) => i.id === "asks"), "等人批准的排在等你处理里");
  assert.equal(groups.listed[0].id, "urgent");
  assert.ok(needsYou(item("x", "held")) && !needsYou(item("x", "working")));
});

test("什么都没改的，不给推送", () => {
  const held = (code) => itemActions(item("x", "held", { worktree: "w", holds: [{ code, detail: "" }] }));
  assert.ok(!held("no_change").includes("push"));
  assert.ok(held("no_change").includes("revise"), "它可能是在问人");
  assert.ok(held("test").includes("push") && held("test").includes("diff"));
  assert.ok(!itemActions(item("x", "failed")).includes("diff"), "还没有工作副本");
});

test("原因按界面语言说，不认识的原样给", () => {
  assert.match(devNoteText({ code: "push", detail: "denied" }), /denied/);
  assert.equal(devNoteText({ code: "later", detail: "原话" }), "原话");
  assert.equal(devErrorText(new Error("exists:C:\\code\\tool")).includes("C:\\code\\tool"), true);
  assert.match(devErrorText(new Error("could not start git: program not found")), /git-scm\.com/);
  assert.match(devNoteText({ code: "download", detail: "could not start git: program not found" }), /git-scm\.com/);
  assert.equal(devErrorText(new Error("something else")), "something else");
});

test("要你点头的，说成问句，不说成已经做了", () => {
  const did = (what, state) => didText({ what, state, title: "T", item: "x", why: "W" });
  for (const what of ["start", "later", "dismiss"]) assert.notEqual(did(what, "asking"), did(what, "done"), what);
  assert.match(did("stop", "refused"), /W/);
  assert.ok(itemActions(item("x", "queued")).includes("first") && !itemActions(item("x", "working")).includes("first"));
});

test("做完的和没用的 PR 等人定，其余收着；定过的不再问", () => {
  const f = (number, kind, verdict, more = {}) => ({ number, kind, verdict, state: "", decided: "", why: "31", points: [], ...more });
  const groups = groupFindings([
    f(9, "pull", "stale"),
    f(3, "issue", "done"),
    f(4, "issue", "partly"),
    f(5, "issue", "done", { decided: "marked" }),
    f(6, "pull", "conflict", { decided: "keep" }),
    f(7, "issue", "", { state: "waiting" }),
  ]);
  assert.deepEqual([groups.ready, groups.rest, groups.looking].map((list) => list.map((x) => x.number)), [[3, 9], [4, 5, 6], [7]]);
  assert.notEqual(findingText(f(1, "issue", "done")), findingText(f(1, "issue", "done", { decided: "closed" })));
  assert.match(findingText(f(1, "issue", "partly", { points: [{ met: true }, { met: false }] })), /1\/2/);
  assert.match(devErrorText(new Error("note:changed_since:#5")), /#5/);
  assert.match(didText({ what: "check", state: "refused", why: "W" }), /W/);
});
