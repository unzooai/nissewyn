import assert from "node:assert/strict";
import test from "node:test";
import { bornFrom, devNeedText, hasNewer, linkText, onlineStage, waitsText } from "../.test-build/dev-platform.mjs";
import { checkText, currentTalk, decision, devErrorText, devNoteText, diaryText, didText, findingText, groupFindings, groupItems, itemActions, lasted, logLines, makingOf, makingPart, modeOf, needsYou, nowText, onlyBad, whatIsWrong, willRetry } from "../.test-build/dev-work.mjs";

const item = (id, status, more = {}) => ({ id, status, updated_at: id, urgent: false, worktree: "", holds: [], ...more });

test("每一项只在一组里出现一次", () => {
  const statuses = ["listed", "queued", "working", "checking", "talking", "held", "branch", "pr", "failed", "dismissed", "done"];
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

test("代码里已经有了的不留在待选里；没做完的写明做到哪", () => {
  const check = (verdict, more = {}) => ({ state: "", verdict, met: 1, all: 3, ...more });
  const groups = groupItems([item("a", "listed", { check: check("done") }), item("b", "listed", { check: check("partly") }), item("c", "listed")]);
  assert.deepEqual(groups.listed.map((i) => i.id), ["b", "c"]);
  assert.match(checkText(check("partly")), /1\/3/);
  assert.ok(checkText(check("", { state: "waiting" })) && !checkText(null) && !checkText(check("")));
});

test("说的话交给还没说完的那一段；做着的也能插话", () => {
  const talk = (id, more) => item(id, "talking", { talk: true, topic_over: false, ...more });
  assert.equal(currentTalk([talk("a"), talk("b"), talk("c", { topic_over: true }), item("d", "listed")]).id, "b");
  assert.equal(currentTalk([talk("a", { status: "done" })]), null);
  assert.ok(itemActions(item("x", "working")).includes("revise"));
  assert.ok(itemActions(talk("x", { worktree: "w" })).includes("check"));
});

test("等你同意计划的不给推送，用完限额的能接着做", () => {
  const held = (code) => itemActions(item("x", "held", { worktree: "w", holds: [{ code, detail: "" }] }));
  assert.ok(!held("plan").includes("push"));
  assert.ok(held("budget").includes("start") && held("rounds").includes("start") && !held("review").includes("start"));
});

test("one line says where the work is", () => {
  const now = { stage: null, step: 0, steps: 0, planning: false, repairs: 0 };
  assert.equal(nowText({ status: "working", now }), "Writing code");
  assert.equal(nowText({ status: "working" }), "Writing code", "an older runtime says nothing");
  const stage = { what: "test", name: "", command: "x", started_at: "" };
  assert.equal(nowText({ status: "checking", now: { ...now, stage, step: 2, steps: 3 } }), "Step 2 of 3 · Running the tests");
  assert.equal(nowText({ status: "working", now: { ...now, repairs: 1 } }), "Did not pass, fixing it (try 1)");
  assert.deepEqual([lasted(-5), lasted(65_000), lasted(3_661_000)], ["0:00", "1:05", "1:01:01"]);
});

test("lines that went wrong stand out, and those that say nothing did do not", () => {
  const bad = (line) => logLines(line)[0].bad;
  for (const line of ["error[E0308]: mismatched types", "AssertionError: 1 != 2", "FAILED (failures=1)", "✖ adds numbers", "test result: FAILED. 3 passed; 1 failed; 0 ignored", "Traceback (most recent call last):", "not ok 3 - x"]) assert.ok(bad(line), line);
  for (const line of ["test result: ok. 12 passed; 0 failed; 0 ignored", "0 errors, 2 warnings", "test an_error_is_told ... ok", "compiled", "ok 3 - x"]) assert.ok(!bad(line), line);
  const lines = logLines("a\nb\nc\nd\nerror here\ne\nf\ng\nh\n");
  assert.deepEqual(onlyBad(lines).map((l) => l.text), ["c", "d", "error here", "e", "f", "…"]);
});

test("a stopped item says what was tried and what there is to decide", () => {
  const held = (code, more = {}) => decision(item("x", "held", { holds: [{ code, detail: "" }], error: null, ...more }));
  assert.equal(held("test", { worked: 1500, repairs: 2 }).tried, "Worked for 25 min · Tried to fix it 2 times after it did not pass");
  assert.equal(held("test", { repairs: 4294967295 }).tried, "", "a mark, not a count");
  const said = { tried: "a cache", on: "no paging", decide: "Page it?" };
  assert.deepEqual(held("no_change", { worked: 1500, stuck: said }), said, "its own words come first");
  for (const code of ["test", "review", "secret", "pipeline", "many_files", "many_lines", "time", "budget", "no_change", "stray"]) assert.ok(held(code).decide, code);
  assert.equal(held("plan"), null, "the steps are shown instead");
  assert.equal(decision(item("x", "working", { error: null })), null);
  assert.ok(decision(item("x", "failed", { error: { code: "agent", detail: "" } })).decide);
  const actions = itemActions(item("x", "held", { worktree: "w", holds: [{ code: "time", detail: "120" }] }));
  assert.ok(actions.includes("start") && actions.includes("revise") && !actions.includes("push"));
});

test("只在这台电脑上的项目，做好的由人放进去；在 GitHub 上的没有这一步", () => {
  const done = { status: "branch", worktree: "w", holds: [] };
  assert.equal(itemActions(done, true)[0], "take");
  assert.ok(!itemActions(done).includes("take"));
  assert.ok(!itemActions({ ...done, status: "pr" }, true).includes("take"));
  assert.ok(!itemActions({ ...done, status: "held" }, true).includes("take"));
  assert.match(devErrorText(new Error("not_on_base:main")), /main/);
  assert.ok(!/unsaved_changes/.test(devErrorText(new Error("unsaved_changes"))));
});

test("从零做的软件，随时说得出到哪了、轮到谁", () => {
  const at = (status, state, more = {}) => makingOf([item("other", "listed"), item("x", status, { goal: { fresh: true, state }, ...more })])?.stage;
  assert.equal(makingOf([item("x", "working", { goal: { state: "going" } })]), null, "老项目用原来的页面");
  assert.equal(at("queued", "planning"), "planning");
  assert.equal(at("held", "proposed"), "agree");
  assert.equal(at("queued", "going"), "making");
  assert.equal(at("checking", "going"), "making");
  assert.equal(at("working", "going", { waiting: true }), "asks");
  assert.equal(at("checking", "going", { waiting: true }), "asks", "审查的也会问");
  assert.equal(at("held", "going"), "stuck");
  assert.equal(at("failed", "planning"), "stuck");
  assert.equal(at("branch", "done"), "ready");
  assert.equal(at("branch", "going"), "making", "还有下一步");
  assert.equal(at("done", "done"), "taken");
  assert.equal(at("dismissed", "going"), undefined);
  assert.equal(makingPart("asks", true), 1, "列步骤时问的，还没到做");
  assert.deepEqual(["planning", "agree", "making", "asks", "stuck", "ready", "taken"].map((stage) => makingPart(stage)), [1, 1, 2, 2, 2, 3, 4]);
});

test("停下来时有一个该点的按钮，要细看的不给", () => {
  const goal = { fresh: true, state: "going" };
  const held = (...codes) => itemActions(item("x", "held", { worktree: "w", goal, holds: codes.map((code) => ({ code, detail: "" })) }), true);
  assert.equal(held("review")[0], "mend");
  assert.ok(held("review", "no_progress").includes("pass") && !held("review").includes("push"));
  assert.ok(held("test")[0] === "mend" && !held("test").includes("pass"), "测试没过的不能放过去");
  assert.equal(held("no_change")[0], "mend");
  for (const codes of [["secret"], ["review", "secret"], ["pipeline"]]) assert.ok(!held(...codes).includes("mend") && !held(...codes).includes("pass"), codes.join());
  assert.equal(held("look")[0], "next");
  assert.ok(itemActions(item("x", "held", { worktree: "w", holds: [{ code: "review", detail: "" }] })).includes("push"), "不是分步做的，照旧");
});

test("哪里不对用大白话说，以前没有这句的用原话", () => {
  const review = { fine: false, summary: "", by: "r", problems: [{ level: "must", where: "a", what: "RE", plain: "1000日元 没算进去" }, { level: "must", where: "b", what: "old" }, { level: "should", where: "c", what: "no" }] };
  const wrong = whatIsWrong({ holds: [{ code: "review", detail: "" }], review });
  assert.deepEqual([wrong.points, wrong.more], [["1000日元 没算进去", "old"], 0]);
  assert.match(wrong.title, /2/);
  assert.equal(whatIsWrong({ status: "held", holds: [{ code: "secret", detail: "" }] }), null);
  assert.ok(!/400/.test(whatIsWrong({ status: "failed", holds: [], error: { code: "plan", detail: "code 400" } }).title), "报错原文收在详细里");
});

test("自己会再试的不算等人；看一眼和再试各有各的说法", () => {
  const later = item("x", "failed", { goal: { fresh: true, state: "going" }, not_before: "2026-12-29T10:00:00Z" });
  assert.ok(willRetry(later) && !needsYou(later) && needsYou({ ...later, not_before: "" }));
  assert.ok(itemActions(later).includes("stop"));
  assert.equal(makingOf([later]).stage, "retry");
  assert.equal(makingOf([{ ...later, status: "held", holds: [{ code: "look", detail: "0" }] }]).stage, "look");
  assert.match(devNoteText({ code: "look", detail: "0" }), /1/);
  assert.deepEqual([modeOf({}, true), modeOf({ mode: "" }, false), modeOf({ mode: "step" }, true)], ["go", "usual", "step"]);
});

test("自己会接着做的不算停下，做过什么用它的口气说", () => {
  const held = { status: "held", holds: [{ code: "test", detail: "" }], goal: { fresh: true, state: "going" } };
  assert.equal(makingOf([held]).stage, "stuck");
  assert.equal(makingOf([{ ...held, goes_on: true }]).stage, "making");
  assert.equal(makingOf([{ ...held, status: "failed", goal: { fresh: true, state: "planning" }, goes_on: true }]).stage, "planning");
  assert.equal(needsYou({ ...held, goes_on: true }), false);
  const say = (code, detail = "") => diaryText({ at: "", code, detail });
  assert.match(say("handed", "agy>claude-code"), /Claude/);
  assert.doesNotMatch(say("handed", "agy>claude-code"), />|claude-code/);
  assert.notEqual(say("finished", "0"), say("finished", "2"));
  assert.equal(say("something_newer"), "", "不认识的不说");
});

test("体检里必过的没过，待确认里说清是几项", () => {
  assert.equal(devNeedText("health", 3), "Required health checks that failed: 3");
  const others = ["plan", "release_ready", "release_blocked", "release_draft", "expiry", "held"].map((what) => devNeedText(what));
  assert.equal(new Set([...others, devNeedText("health", 3)]).size, 7, "各说各的");
});

test("内存不够先不自动开工，页面上说明原因", () => {
  assert.equal(waitsText("memory"), "Less than 2 GB of memory is free. Nothing starts by itself for now");
});

test("分享图打不开，说明原因和地址；其余照旧", () => {
  const image = "https://example.com/a.png?x=1|2";
  const said = ["HTTP 404", "not_an_image", "not_outside", "no_answer", "bad_address"].map((why) => linkText(`share_image|${why}|${image}`));
  assert.equal(said[0], `The share image does not open, the server answered HTTP 404 instead of an image: ${image}`);
  assert.equal(new Set(said).size, 5, "各说各的");
  assert.ok(said.every((s) => s.endsWith(image) && !s.includes("share_image")));
  assert.equal(linkText(`title\nshare_image|HTTP 404|${image}`), `Missing: title · ${said[0]}`);
  assert.equal(linkText("og:image, description"), "Missing: og:image, description");
  assert.equal(linkText("HTTP 500"), "HTTP 500");
  assert.equal(linkText("not_a_download"), "should be an installer or archive, but opens as a web page");
});

test("给别人用：没点公开就不算上线，退回来的那一版不再催着更新", () => {
  const at = (more) => onlineStage({ state: "", kind: "site", next: null, live: null, ...more });
  const one = { commit: "a", at: "" };
  assert.equal(onlineStage(null), "start");
  assert.equal(at({}), "start");
  assert.equal(at({ next: one }), "show");
  assert.equal(at({ next: one, live: one }), "live");
  assert.equal(at({ live: one, state: "building" }), "building");
  assert.equal(at({ kind: "package", next: one }), "package");
  assert.equal(at({ kind: "server" }), "server");
  assert.ok(hasNewer({ live: one, newest: "b", passed_over: "" }));
  assert.ok(!hasNewer({ live: one, newest: "b", passed_over: "b" }) && !hasNewer({ live: one, newest: "a", passed_over: "" }));
  for (const code of ["online_node", "online_sign_in", "online_test", "online_secret", "online_went_back", "online_cut_off"]) assert.notEqual(devNoteText({ code, detail: "" }), code);
});

test("交给智能体定合并的：它在定就不打扰人，拿不准才算等你", () => {
  const pr = (state) => ({ id: state, status: "pr", waiting: false, not_before: "", goes_on: false, updated_at: "", holds: [], merge: { state, why: null, by: "" } });
  assert.equal(needsYou(pr("waiting")), false);
  assert.equal(needsYou(pr("person")), true);
  const groups = groupItems([pr("waiting"), pr("person"), pr("")]);
  assert.deepEqual(groups.attention.map((i) => i.id), ["person"]);
  assert.deepEqual(groups.delivered.map((i) => i.id).sort(), ["", "waiting"]);
});

test("设计稿：在画的不打扰人，画好等你挑，挑中就是同意", () => {
  const at = (state, more = {}) => ({ id: state, status: "held", waiting: false, not_before: "", goes_on: false, updated_at: "", holds: [{ code: state === "making" ? "draw" : "choose", detail: "" }], goal: { fresh: true, state: "proposed", steps: [], look: { state, kind: "", shown: [], chosen: 0, tries: 0 } }, ...more });
  assert.equal(needsYou(at("making")), false);
  assert.equal(needsYou(at("choose")), true);
  const groups = groupItems([at("making"), at("choose")]);
  assert.deepEqual(groups.active.map((i) => i.id), ["making"], "在画的列在「正在做」，不会不见");
  assert.deepEqual(groups.attention.map((i) => i.id), ["choose"]);
  assert.equal(makingOf([at("making")]).stage, "drawing");
  assert.equal(makingOf([at("choose")]).stage, "choose");
  assert.deepEqual(itemActions(at("choose"), true), ["dismiss"], "挑图的按钮在设计稿那里，不能直接推送");
  assert.notEqual(devErrorText("already_drawing"), "already_drawing");
});

test("规划里的依据说成人话，认不出来的不编", () => {
  assert.equal(bornFrom(["issue-5", "issue-7", "owner-1"]), "what you said, Issue #5 #7");
  assert.equal(bornFrom([]), "Nothing found to base it on");
  assert.ok(!/paste|a1b2/.test(bornFrom(["paste-x", "a1b2", "others", "code"])));
  const needs = ["direction", "ideas", "look", "plan", "held"].map((what) => devNeedText(what, 2));
  assert.equal(new Set(needs).size, 5, "各说各的");
});
