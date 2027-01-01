/** 本地回放报价、歌词模式与提示词，禁用 IPC 和网络。 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import ts from "typescript";

function load(name, dependencies = {}) {
  const src = readFileSync(new URL("../src/components/assets/" + name + ".ts", import.meta.url), "utf8");
  const { outputText } = ts.transpileModule(src, {
    compilerOptions: {module:ts.ModuleKind.CommonJS, target:ts.ScriptTarget.ES2022},
  });
  const out = {};
  new Function("require", "exports", outputText)(id => {
    assert.ok(Object.hasOwn(dependencies, id));
    return dependencies[id];
  }, out);
  return out;
}
const compiler = load("HappyShrimpPromptCompiler");
const guard = load("HappyShrimpGuard", {"./HappyShrimpPromptCompiler":compiler});
const account = { region:"cn", webOrigin:"local", signedIn:true, limits:{cliGenerationAllowed:true},
  profile:{id:"123", appId:"app"} };
const draft = {prompt:"soft",title:"A",style:"piano",lyrics:"",batchSize:1,model:"happyshrimp-2.0",
  instrumental:false,negativeTags:"",vocalGender:"f",styleWeight:"0",weirdness:""};
const build = (patch = {}) => compiler.buildHappyShrimpMusicInput({...draft,...patch}, "cn");

test("时长、情绪、声线分开，纯音乐不带角色描述和参考路径",()=>{
  const brief = {styleDescription:"轻快",mood:"期待",vocalPersona:"清亮",vocalLanguage:"粤语",
    instruments:["钢琴","钢琴"], referenceAudioRelPath:"private.wav",durationSec:24,isInstrumental:true};
  const a = compiler.compileHappyShrimpPrompt(brief);
  const b = compiler.compileHappyShrimpPrompt({...brief,durationSec:180,isInstrumental:false});
  assert.match(a,/期待.*钢琴.*24/);
  assert.doesNotMatch(a,/清亮|粤语|private|钢琴.*钢琴/);
  assert.match(b,/清亮.*粤语.*180/);
  assert.doesNotMatch(b,/private/);
  assert.ok(compiler.compileHappyShrimpPrompt({...brief, styleDescription:"长".repeat(5100)}).endsWith("24 秒"));
});
test("手写提示词和合法零权重保留，空歌词与自填歌词分流",()=>{
  const auto = build({prompt:"手改"});
  assert.equal(auto.prompt,"手改");
  assert.equal(auto.styleWeight,0);
  for (const name of ["title","style","lyrics"]) assert.ok(!(name in auto));
  assert.equal(build({lyrics:"已填"}).title,"A");
  assert.equal(build({instrumental:true, lyrics:"已填"}).lyrics,undefined);
  assert.equal(build({instrumental:true}).vocalGender,undefined);
});
test("账号、站点、输入、权限、曲数及模型变化均使报价无效",()=>{
  const snapshot = guard.createAccountSnapshot;
  const quote = {model:draft.model,batchSize:1,region:"cn"};
  const bound = guard.createBoundQuote({quote,canonicalInput:build(),accountSnapshot:snapshot(account)});
  const valid = (user,patch,record=bound) => guard.isBoundQuoteMatching(record,
    compiler.serializeHappyShrimpMusicInput(build(patch)),snapshot(user));
  assert.equal(valid(account),true);
  for(const user of [null,{...account,signedIn:false},{...account,region:"global"},
    {...account,profile:{...account.profile,id:"321"}},{...account,limits:{}}]) assert.equal(valid(user),false);
  for(const patch of [{prompt:"b"},{model:"x"},{batchSize:3},{styleWeight:"1"},{lyrics:"x"}]) assert.equal(valid(account,patch),false);
  assert.equal(valid(account,{}, {...bound,quote:{...quote,batchSize:2}}),false);
});
test("未知建单单独处理，不能视作确定未扣费",()=>{
  for (const err of [new Error("[SUBMIT_OUTCOME_UNKNOWN]"),{error:{code:"SUBMIT_OUTCOME_UNKNOWN",message:"?"}}]) {
    assert.equal(guard.classifySubmitError(err).outcomeUnknown,true);
  }
  assert.equal(guard.classifySubmitError({code:"CONFIRMATION_REQUIRED",message:"!"}).outcomeUnknown,false);
});
test("同一账号不能并发重复提交，未知状态重开仍需核查，切账号互不污染", () => {
  const a = guard.getAccountScopeKey(account);
  const b = guard.getAccountScopeKey({...account,region:"global"});
  assert.equal(guard.beginSubmission(a),true);
  assert.equal(guard.beginSubmission(a),false);
  guard.finishSubmission(a,true);
  assert.equal(guard.submission(a),"unknown");
  assert.equal(guard.beginSubmission(a),false);
  assert.equal(guard.beginSubmission(b),true);
  guard.finishSubmission(b);
  assert.equal(guard.submission(a),"unknown");
  guard.finishSubmission(a);
  assert.equal(guard.submission(a),undefined);
});
