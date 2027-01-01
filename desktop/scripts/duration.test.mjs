/** 工作台时长输入、切集和本地草稿对照。只使用内存数据，不需要 Tauri 或联网。 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { renderToStaticMarkup } from "react-dom/server";
import * as jsx from "react/jsx-runtime";
import ts from "typescript";

function load(file, extra = {}) {
  const source = readFileSync(new URL("../src/" + file, import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(source, {
    compilerOptions: { module: ts.ModuleKind.CommonJS, jsx: ts.JsxEmit.ReactJSX, target: ts.ScriptTarget.ES2022 },
  });
  const exports = {};
  const modules = { "react/jsx-runtime": jsx, "../../i18n": { useI18n: () => ({ t: zh => zh }) }, ...extra };
  new Function("require", "exports", outputText)(name => {
    assert.ok(Object.hasOwn(modules,name), name);
    return modules[name];
  }, exports);
  return exports;
}

const lengths = load("types/cutLength.ts");
const { DurationField } = load("components/script/DurationField.tsx");
const { DurationSummary } = load("components/script/DurationSummary.tsx", { "../../types/cutLength": lengths });

test("no presets, free input, exact and clear", () => {
  let value;
  const field = () => DurationField({ value, change: v => { value = v; } });
  const markup = renderToStaticMarkup(field());
  assert.match(markup, /自动安排/);
  assert.doesNotMatch(markup, /datalist|<option/);
  const input = () => field().props.children[0].props.children[1].props;
  input().onChange({target:{value:"173"}});
  assert.deepEqual(value, {seconds:173,mode:"ceiling"});
  field().props.children[1].props.children[0].props.onChange({target:{value:"exact"}});
  assert.match(renderToStaticMarkup(field()), /2:53/);
  assert.equal(lengths.compileLength(value).durationExact, true);
  input().onChange({target:{value:""}});
  assert.deepEqual(lengths.compileLength(value), {targetEpisodeSec:0,durationCeiling:false,durationExact:false});
});

test("episode beats pack defaults, explicitly automatic beats original launch", () => {
  const launch = { mode:"ceiling", seconds:123 };
  const saved = { targetEpisodeSec:173, durationExact:true };
  assert.equal(lengths.initialLength(launch).durationCeiling,true);
  assert.equal(lengths.initialLength(launch,saved).durationExact,true);
  assert.equal(lengths.initialLength(launch,saved,{director_target_sec:0}).targetEpisodeSec,0);
  const prior = lengths.initialLength(launch,saved,{director_target_sec:83});
  assert.deepEqual(prior,{targetEpisodeSec:83,durationCeiling:false,durationExact:false});
});

test("stored shortfall distinct from next limit, no false warning on early finish", () => {
  const ep = {planned_cut_sec:76.6,director_target_sec:80,duration_exact:true,
    duration_report:{generated_sec:78,previous_sec:94,note:"保留对照，合并说明。",after:["打开盒盖。"]}};
  const cfg = {targetEpisodeSec:80,durationCeiling:true};
  const summary = () => renderToStaticMarkup(DurationSummary({ep,cfg}));
  assert.match(summary(),/还差 3.4s/);
  assert.match(summary(),/重编后应用/);
  assert.match(summary(),/保留对照，合并说明。/);
  assert.match(summary(),/94s → 76.6s/);
  ep.duration_exact=false;
  ep.duration_ceiling=true;
  assert.doesNotMatch(summary(),/还差|超出|重编后应用/);
});

test("switching the mode at the same duration targets one episode", () => {
  const ep = {director_target_sec:137,duration_ceiling:true};
  assert.equal(lengths.changedLength(ep, {targetEpisodeSec:137,durationExact:true}), true);
  assert.equal(lengths.changedLength(ep, {targetEpisodeSec:137,durationCeiling:true}), false);
  assert.equal(lengths.changedLength(ep, {targetEpisodeSec:0}), true);
});

test("actual timeline deltas, adjustment provenance, ambiguous source and legacy fallback", () => {
  const report = {
    previous_sec:14,generated_sec:13,before:["旧行"],
    changes:[
      {source:"她向窗外挥手",ms:[6200,4100],shots:[3,2],frames:["挥手","转身挥手"]},
      {source:"末尾",ms:[0,1000],shots:[0,1],frames:["","钟停摆"]}
    ],
    adjustment:{before_ms:12800,moves:[{from:[1,2],to:[2,1],ms:200}]}
  };
  const html=()=>renderToStaticMarkup(DurationSummary({
    ep:{planned_cut_sec:12,director_target_sec:12,duration_exact:true,duration_report:report},
    cfg:{targetEpisodeSec:12,durationExact:true}
  }));
  assert.match(html(),/6.2s → 4.1s \(-2.1s\)/);
  assert.match(html(),/12.8s/);
  assert.match(html(),/T1 \/ 镜2 → T2 \/ 镜1/);
  assert.match(html(),/未匹配/);
  assert.match(html(),/转身挥手/);
  assert.doesNotMatch(html(),/旧行|删去/);
  delete report.changes;
  assert.match(html(),/旧行/);
});
