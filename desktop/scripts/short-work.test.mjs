/** 短作品立项与声音预演的离线交互契约。只触发真实组件回调，不启动 webview 或访问模型。 */
import assert from "node:assert/strict";
import test from "node:test";
import { readFileSync } from "node:fs";
import { setImmediate } from "node:timers/promises";
import * as jsx from "react/jsx-runtime";
import ts from "typescript";

function view(path, deps = {}) {
  const slots = [];
  let cursor = 0;
  const hooks = {
    useState(initial) {
      const i = cursor++;
      if (i >= slots.length) slots[i] = initial;
      return [slots[i], value => { slots[i] = value; }];
    },
    useEffect() {},
  };
  const imports = {
    react: hooks, "react/jsx-runtime": jsx, "lucide-react": {},
    "../../i18n": { useI18n: () => ({ t: zh => zh }) },
    ...deps,
  };
  const src = readFileSync(new URL("../src/components/" + path, import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(src, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022, jsx: ts.JsxEmit.ReactJSX },
  });
  const out = {};
  new Function("require", "exports", outputText)(id => {
    assert.ok(Object.hasOwn(imports, id), id);
    return imports[id];
  }, out);
  return { out, render: (name, props) => { cursor = 0; return out[name](props); } };
}
function nodes(el, type) {
  if (!el || !el.props) return [];
  return [...(el.type === type ? [el.props] : []),
    ...[el.props.children].flat(Infinity).flatMap(child => nodes(child, type))];
}
function text(el) {
  if (typeof el === "string") return el;
  return el?.props ? [el.props.children].flat(Infinity).map(text).join("") : "";
}
function button(el, name) {
  return nodes(el, "button").find(b => text({ props: b }).includes(name));
}

test("短稿无 IP 也能直接写，沿用题意、声音要求和时长，纯文案只立项", () => {
  const seed = view("setup/campaignDraftSeed.ts", { "../../services/campaignService": {} }).out;
  const tab = view("setup/IpStoryLaunchTab.tsx", {
    "./campaignDraftSeed": seed, "./StoryModeField": { StoryModeField: "method" },
    "../script/DurationField": { DurationField: "length" },
    "../inspiration/GoalPicker": { GoalPicker: "purpose" },
    "../inspiration/InspirationButton": { InspirationButton: "idea" },
    "../../store/useStudioStore": { useStudioStore: sel => sel({}) },
    "../../services/ipVaultService": {},
  });
  let sent, draft, film;
  const draw = (slug = "demo") => tab.render("IpStoryLaunchTab", {
    slug, contentLanguage: "zh-CN", busy: false, selectedSkillIds: ["dialogue-subtext"],
    onLaunch: input => { sent = input; }, onCreateDraftBrief: input => { draft = input; },
    onShortFilm: input => { film = input; },
  });
  assert.equal(button(draw(), "写成短篇正文").disabled, true);
  assert.equal(nodes(draw(), "purpose")[0].context, "short");
  assert.equal(nodes(draw(), "purpose")[0].value, "short");
  nodes(draw(), "idea")[0].onUse("给一段抓住心的散文。");
  button(draw(), "写成短篇正文").onClick();
  assert.equal(sent.adaptationGoal, "short");
  button(draw(), "新建商业活动").onClick();
  assert.equal(draft.adaptationGoal, "short");
  button(draw(), "商业合作").onClick();
  assert.equal(nodes(draw(), "purpose")[0].value, "ad");
  nodes(draw(), "purpose")[0].change("short");
  assert.equal(nodes(draw(), "purpose")[0].value, "short");
  nodes(draw(), "idea")[0].onUse("请保留真实的那一天", "diary");
  assert.ok(button(draw(""), "写成短篇正文").disabled);
  assert.equal(nodes(draw(), "method")[0].value, "quick");
  nodes(draw(), "method")[0].change("deep");
  nodes(draw(), "length")[0].change({ mode: "exact", seconds: 43 });
  nodes(draw(), "input").filter(x => x.type === "checkbox").at(-1).onChange({target:{checked:true}});
  button(draw(), "写成短篇正文").onClick();
  assert.equal(sent.ipId, "");
  assert.equal(sent.episodeIdea, "请保留真实的那一天");
  assert.equal(sent.creativeMode, "deep");
  assert.equal(sent.adaptationGoal, "diary");
  assert.equal(sent.targetStoryChars, 0);
  assert.equal(sent.targetDurationSec, 43);
  assert.equal(sent.durationMode, "exact");
  assert.deepEqual(sent.enabledSkillIds, ["dialogue-subtext"]);
  assert.equal(sent.sound.noSfx, true);
  nodes(draw(), "idea")[0].onUse("  原话与结尾保留。\n");
  button(draw(), "独立短片 · 从想法或剧本开始").onClick();
  assert.equal(film.episodeIdea, "  原话与结尾保留。\n");
  assert.equal(film.targetDurationSec,43);
  assert.equal(film.durationMode,"exact");
  assert.equal(film.sound.noSfx,true);
  assert.equal(sent.episodeIdea, "请保留真实的那一天");
  button(draw(), "纯宣发").onClick();
  assert.equal(button(draw(), "独立短片 · 从想法或剧本开始"), undefined);
  assert.equal(button(draw(), "写成短篇正文"), undefined);
  assert.equal(nodes(draw(), "method").length, 0);
  button(draw(), "新建商业活动").onClick();
  assert.equal(draft.sound.noSfx, true);
  assert.equal(draft.durationBudget.deliveryKind, "copy_only");
});

test("配乐预演只调本机接口，未保存、审批失效、纯文案和连载不会进入设计", async () => {
  const calls = [];
  const state = { activeDetail: { overview: { slug: "sample" } } };
  const card = view("assets/StorySoundCard.tsx", {
    "../../services/musicService": {
      async previewStorySound(slug) {
        calls.push(slug);
        return { data: { music: "器乐", sounds: [], notes: [], wavBase64: "d2F2" } };
      },
      async arrangeStorySound() { throw new Error("不应调用"); },
    },
    "../../store/useStudioStore": { useStudioStore: { getState: () => state } },
  });
  const draw = (patch = {}, hasChanges = false) => card.render("StorySoundCard", {
    disabled: false, hasChanges, lock: () => {}, detail: {
      workspace: { projectMode: "ip_story", allowedActions: ["compile_drama"], blockedReasons: {}, ...patch },
      overview: { slug: "sample", chapterCount: 1 },
      musicPack: { story_score: { music: null, idea: "音效", seconds: 10, effects: [], missing: [] } },
    },
  });
  assert.equal(draw({ projectMode: "serial_novel" }), null);
  assert.equal(draw({ deliveryKind: "copy_only" }), null);
  assert.ok(button(draw({}, true), "本地试听").disabled);
  assert.ok(button(draw({ approvalStale: true }), "设计").disabled);
  button(draw(), "本地试听").onClick();
  await setImmediate();
  assert.deepEqual(calls, ["sample"]);
  assert.equal(nodes(draw(), "audio")[0].src, "data:audio/wav;base64,d2F2");
});

test("审读页的历史选稿意见与另一稿只读，不自动替换正文", () => {
  const note = view("reader/ShortReadNote.tsx");
  const record = { reason: "短，留有余味", tied: true, other: { title: "别稿", text: "另一段\n正文" } };
  const el = note.render("ShortReadNote", { record });
  assert.match(text(el), /立项时的试读记录.*沿用首稿.*别稿.*另一段\n正文/s);
  assert.equal(nodes(el, "button").length, 0);
  assert.equal(nodes(el, "details")[0].open, undefined);
  const only = note.render("ShortReadNote", { record: { ...record, tied: false, other: null } });
  assert.match(text(only), /看试读意见/);
  assert.doesNotMatch(text(only), /另一稿|首稿/);
});

test("自由短稿与小说缺省值互不覆盖，跨入口可沿用显式目标", () => {
  const adaptation = view("../types/adaptation.ts").out;
  const pick = view("inspiration/GoalPicker.tsx", { "../../types/adaptation": adaptation });
  const draw = (context, value) => pick.render("GoalPicker", { context, value, change() {} });
  assert.equal(nodes(draw(), "select")[0].value, "original");
  assert.equal(nodes(draw("short"), "select")[0].value, "short");
  assert.ok(!text(draw("short")).includes("沿用小说流程"));
  assert.ok(!text(draw()).includes("自由短稿"));
  assert.ok(text(draw("short_script", "story")).includes("自由短稿"));
  assert.equal(adaptation.destinationGoal("short", false), "original");
  assert.equal(adaptation.destinationGoal("original", true), "short");
  for (const t of ["event", "diary", "ad", "story"]) {
    assert.equal(adaptation.destinationGoal(t, true), t);
    assert.equal(adaptation.destinationGoal(t, false), t);
  }
});
