/** 短片选稿离线交叉验收。真实服务门面和 React 回调，IPC 替身只记入参，无模型请求。 */
import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import ts from "typescript";
import * as jsx from "react/jsx-runtime";
import * as react from "react";
import { renderToStaticMarkup } from "react-dom/server";

function load(file, dependencies = {}) {
  const text = readFileSync(new URL("../src/" + file, import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(text, {compilerOptions:{
    target:ts.ScriptTarget.ES2022, module:ts.ModuleKind.CommonJS, jsx:ts.JsxEmit.ReactJSX,
  }});
  const out = {};
  new Function("require","exports",outputText)(id => {
    assert.ok(Object.hasOwn(dependencies,id), "unexpected import " + id);
    return dependencies[id];
  },out);
  return out;
}
const dir = "components/shortFilm/";
const state = load(dir + "filmState.ts");
const drafts = load(dir + "filmDraftCache.ts");
const calls = [];
const api = load("services/shortFilmService.ts", {
  "./ipcService": {callIpc: (cmd, args) => { calls.push({cmd,args}); return Promise.resolve({}); }},
});
const deps = {
  "react/jsx-runtime":jsx, "../../services/shortFilmService":api, "./filmState":state,
  "../../i18n": {useI18n:()=>({t:zh=>zh})},
};
const {FilmBatch} = load(dir + "FilmBatch.tsx", {
  ...deps, "./FilmFollowUp":load(dir + "FilmFollowUp.tsx",{...deps,react}),
});
const {FilmReferences} = load(dir + "FilmReferences.tsx",deps);
function fixture() {
  const cards = ["first","second"].map((candidateId,i)=>({
    candidateId, candidateRev:i+1, contentSha256:"hash-"+i, slotLabel:"方案"+i, synopsis:"原稿"+i,
    checkFindings:[], revisions:[],
  }));
  return {
    slug:"demo",enabled:true,
    workspace:{projectMode:"ip_story",allowedActions:["short_film_open","short_film_generate","short_film_edit","short_film_select"]},
    latestCommission:{revision:8,commissionHash:"upstream",materials:[]}, briefSync:{linked:false,outdated:false},
    activeBatch:{batchId:"a", commissionRev:8, commissionHash:"upstream", candidates:cards, parseWarnings:[]},
    recommendations:[{batchId:"a", commissionRev:8, verdict:"pick", topPickId:"second", acceptableIds:["second"],
      excludedIds:[], rounds:[], candidateNotes:{}, createdAt:"2026-01-01T12:30:00Z"}],
  };
}
const run = job => job();
function buttons(el) {
  if (!el?.props) return [];
  if (el.type === "button") return [el.props];
  return [el.props.children].flat(Infinity).flatMap(buttons);
}
test("立项保留原话、时长、演员与声音，不借用小说写作档位推断授权", async () => {
  calls.length=0;
  const input=api.initialCommission({slug:"demo",episodeIdea:"  想法\n",creativeMode:"deep",storyType:"holiday_promo",
    targetDurationSec:43,durationMode:"exact",selectedMemberIds:["id"],ipId:"ip",sound:{noDialogue:true},adaptationGoal:"tour"});
  assert.equal(input.rawRequest,"  想法\n");
  assert.equal(input.authScope,"fidelity");
  assert.equal(input.durationMode,"exact");
  assert.equal(input.deliveryGoal,"tour");
  assert.equal(input.storyType,"holiday_promo");
  assert.equal(input.sound.noDialogue,true);
  assert.deepEqual(input.selectedMemberIds,["id"]);
  assert.equal(input.creativeMode,undefined);
  await api.shortFilm.create(input);
  assert.deepEqual(calls,[{cmd:"short_film_init_project_cmd",args:{input}}]);
});

test("并列、拒绝、分歧与旧票不高亮首案，不阻止手选；版本变更禁用旧票和旧选稿", () => {
  for (const verdict of ["tie","reject","split","stale"]) {
    const view=fixture();
    if (verdict==="stale") view.recommendations[0].staleAfterEdit=true;
    else view.recommendations[0].verdict=verdict;
    const ui=state.filmView(view);
    assert.equal(ui.canSelect,true);
    assert.equal(ui.pick,undefined);
    const html=renderToStaticMarkup(jsx.jsx(FilmBatch,{view,run}));
    assert.ok(html.includes("原稿0") && html.includes("原稿1"));
    assert.ok(!html.includes("读者推荐"));
  }
  const view=fixture();
  view.currentSelection={batchId:"a",candidateId:"first",candidateRev:1,contentSha256:"hash-0"};
  assert.ok(state.filmView(view).selected(view.activeBatch.candidates[0]));
  view.latestCommission.revision++;
  assert.equal(state.filmView(view).selected(view.activeBatch.candidates[0]),false);
  assert.equal(state.filmView(view).canSelect,false);
  assert.equal(state.filmView(view).pick,undefined);
});

test("每一轮的匿名理由可以核对到对应的原稿，调换展示次序不影响盲标",()=>{
  const view=fixture();
  view.activeBatch.candidates.reverse();
  view.recommendations[0].rounds=[
    {roundIndex:1,verdict:"pick",topPickId:"second",blindMap:{甲:"first",乙:"second"},keyReason:"乙更好"},
    {roundIndex:2,verdict:"pick",topPickId:"second",blindMap:{乙:"first",甲:"second"},keyReason:"甲更好"},
  ];
  const html=renderToStaticMarkup(jsx.jsx(FilmBatch,{view,run}));
  assert.ok(html.includes("甲 = 方案0 · 乙 = 方案1") && html.includes("甲 = 方案1 · 乙 = 方案0"));
});

test("手选卡片按所见原件绑定，推荐与换序均不会自动采纳或批准",async()=>{
  const view=fixture();
  calls.length=0;
  view.activeBatch.candidates.reverse();
  let continued=0;
  const actions=buttons(FilmBatch({view,run,next:()=>continued++}));
  await actions.find(x=>String(x.children).includes("匿名推荐")).onClick();
  await actions.find(x=>String(x.children).includes("换序复读")).onClick();
  assert.deepEqual(calls.map(c=>c.args.input.mode),["standard_single","deep_rotated"]);
  assert.ok(calls.every(c=>c.cmd==="short_film_recommend_pitches_cmd"));
  assert.equal(continued,0);
  const choose=actions.filter(x=>x.children==="采用并进入剧本");
  assert.equal(choose.length,2);
  await choose[1].onClick();
  assert.equal(continued,1);
  assert.deepEqual(calls.at(-1),{cmd:"short_film_select_source_cmd",args:{input:{slug:"demo",batchId:"a",candidateId:"first",
    guard:{expectedBatchId:"a",expectedCandidateRev:1,expectedContentSha256:"hash-0"}}}});
  await api.shortFilm.revoke(view.slug,"expected");
  assert.equal(calls.at(-1).args.expectedSelectionId,"expected");
});

test("副本不越权，不允许过时的商业要求发起生成、推荐或选稿",()=>{
  for(const patch of [{metadataConflict:true},{deliveryKind:"copy_only"},{projectMode:"serial_novel"},{projectMode:"unknown_readonly"}]){
    const view=fixture(); Object.assign(view.workspace,patch);
    const v=state.filmView(view); assert.ok(!v.canOpen && !v.editable && !v.canGenerate && !v.canSelect);
  }
  const view=fixture(); view.briefSync={linked:true,latestBriefValid:true,outdated:true};
  const v=state.filmView(view);assert.ok(v.editable && !v.canGenerate && !v.canSelect && !v.verdict);
});

test("撤销只清同一会话对应版本，过期副本与写失败不可冒充已缓存",()=>{
  const key={slug:"demo",commission:1,batch:"a",candidate:"first",baseline:"v1-hash"};
  const map=new Map();
  globalThis.window={localStorage:{get length(){return map.size;},key:i=>[...map.keys()][i],
    getItem:k=>map.get(k),setItem:(k,v)=>map.set(k,v),removeItem:k=>map.delete(k)}};
  try {
    const old=drafts.saveDraft(key,"a","a1");
    drafts.saveDraft(key,"b","b1");
    drafts.saveDraft(key,"a","a2");
    drafts.forgetDraft(old);
    assert.equal(drafts.readDraft(key,"a").value,"a2");
    drafts.forgetDraft(drafts.readDraft(key,"a"));
    const copy=drafts.readDraft(key,"new");
    assert.equal(copy.value,"b1");
    assert.equal(drafts.belongsToEditor(copy,key,"new"),false);
    assert.equal(drafts.belongsToEditor(copy,key,"b"),true);
    assert.equal(drafts.belongsToEditor(copy,{...key,baseline:"v2"},"b"),false);
    assert.equal(drafts.saveDraft({...key,baseline:"v2"},"b","oops"),null);
    assert.equal(drafts.readDraft({...key,batch:"other"},"b"),null);
    window.localStorage.setItem=()=>{throw new Error("quota");};
    assert.equal(drafts.saveDraft(key,"b","oops"),null);
    assert.equal(drafts.readDraft(key,"b").value,"b1");
  } finally { delete globalThis.window; }
});

test("旧稿使用自动参考，改用明确清单时保留显式 ID 和发声设置",()=>{
  const shot={characters:["甲"],locations:["甲板"],props:["信封"],assetRefs:["prop-08"],
    dialogue:[{speaker:"甲",delivery:"on_screen",line:"看。"},{speaker:"播报",delivery:"phone_or_speaker",line:"注意。"}]};
  const core=[{name:"信封",assetKey:"clue",kind:"prop",stateLabel:"已拆开"}];
  const render=()=>FilmReferences({core,shot,change:patch=>Object.assign(shot,patch)});
  const find=(el,type)=>!el?.props?[]:el.type===type?[el.props]:[el.props.children].flat(Infinity).flatMap(x=>find(x,type));
  const initial=renderToStaticMarkup(render());
  assert.match(initial,/自动判断/);
  assert.match(initial,/信封 · 已拆开/);
  find(render(),"input")[0].onChange();
  assert.deepEqual(shot.referenceIntent.visualRefs.map(v=>v.assetKey),["clue"]);
  assert.deepEqual(shot.referenceIntent.voiceRefSpeakers,["甲"]);
  buttons(render()).find(b=>b.children==="不额外附图").onClick();
  assert.equal(shot.referenceIntent.noVisualRefsNeeded,true);
  assert.deepEqual(shot.referenceIntent.visualRefs,[]);
  buttons(render()).find(b=>b.children==="恢复自动用图").onClick();
  assert.equal(shot.referenceIntent.noVisualRefsNeeded,false);
  assert.deepEqual(shot.assetRefs,["prop-08"]);
  assert.deepEqual(shot.props,["信封"]);
});
