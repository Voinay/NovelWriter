/** 档位列表、职能继承与旧设置提示的离线渲染回归。 */
import {readFileSync} from "node:fs";
import test from "node:test";
import assert from "node:assert/strict";
import ts from "typescript";
import * as jsx from "react/jsx-runtime";
import {renderToStaticMarkup} from "react-dom/server";

const source = p => readFileSync(new URL("../src/"+p, import.meta.url), "utf8");
const modules = {"react/jsx-runtime":jsx, react:{}, "../../thinkingProfiles.json":{default:JSON.parse(source("thinkingProfiles.json"))}};
function load(path) {
  const {outputText}=ts.transpileModule(source(path),{compilerOptions:{
    jsx:ts.JsxEmit.ReactJSX, module:ts.ModuleKind.CommonJS,target:ts.ScriptTarget.ES2022,
  }});
  const exports={};
  new Function("require","exports",outputText)(id => {assert.ok(Object.hasOwn(modules,id),id);return modules[id];}, exports);
  return exports;
}
modules["../../types/modelRegistry"]=load("types/modelRegistry.ts");
const modes=modules["./thinkingModes"]=load("components/modals/thinkingModes.ts");
const {ThinkingPicker}=load("components/modals/ThinkingPicker.tsx");
test("模型与协议共同决定选项，未知型号不套用别名",()=>{
  assert.deepEqual(modes.thinkingModes("openai_responses","gpt-6.2-sol"),["auto","low","medium","high","xhigh","max"]);
  assert.deepEqual(modes.thinkingModes("openai_chat","deepseek-v4.1-flash-1214"),["auto","off","low","high","max"]);
  assert.deepEqual(modes.thinkingModes("openai_responses","qwen4-max"),["auto","off","low","high","xhigh"]);
  assert.deepEqual(modes.thinkingModes("gemini","models/gemini-4-neon"),["auto","low","medium","high","xhigh"]);
  assert.deepEqual(modes.thinkingModes("anthropic","gpt-6.2-sol"),["auto","off","on"]);
  assert.deepEqual(modes.thinkingModes("openai_chat","other-qwen4-max"),["auto","off","on"]);
  assert.equal(modes.initialThinking("openai_responses","gpt-6.2-sol"),"auto");
});
test("职能继承、显式档位、旧开关与不兼容备用模型有可见区别",()=>{
  const render=props=>renderToStaticMarkup(jsx.jsx(ThinkingPicker,{model:"gpt-6.2-sol",protocol:"openai_responses",role:true,update:()=>{},...props}));
  assert.match(render({value:"inherit",inherit:"high"}),/跟随模型 · 高 · high/);
  assert.match(render({value:"off"}),/旧设置/);
  assert.match(render({value:"max",fallback:{protocol:"openai_chat",model:"qwen4-max"}}),/备用模型不支持/);
  assert.doesNotMatch(render({value:"high",fallback:{protocol:"openai_chat",model:"qwen4-max"}}),/备用模型不支持/);
});
