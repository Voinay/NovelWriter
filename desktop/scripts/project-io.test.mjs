/** 在真实 Zustand slice 上控制 IPC 回包顺序。可用 SLOW_READ_MS=30000 验证慢读。 */
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import ts from "typescript";
import { createStore } from "zustand/vanilla";

const source = readFileSync(new URL("../src/store/store.projects.ts", import.meta.url), "utf8");
const { outputText } = ts.transpileModule(source, {
  compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 },
});

function studio(service) {
  const slice = {};
  new Function("require", "exports", outputText)((name) => {
    assert.equal(name, "../services/studioService");
    return service;
  }, slice);
  const messages = [];
  const store = createStore((...args) => ({
    ...slice.createProjectSlice(...args),
    busyLabel: null,
    pushToast: (...message) => messages.push(message),
  }));
  return { get: store.getState, messages };
}

const detail = (slug, title = slug) => ({
  data: { overview: { slug, seriesTitle: title }, chapterIndex: [{ chapterNum: 1 }], chapters: [] },
  timestamp: 10,
});

test("慢读中可切换，A → B → A 不接收旧详情", async () => {
  const ms = Number(process.env.SLOW_READ_MS ?? 50);
  const service = { fetchProjectDetail: () => delay(ms, detail("A", "old")) };
  const { get } = studio(service);
  let finished = false;
  const first = get().selectProject("A").then(() => { finished = true; });
  service.fetchProjectDetail = async (slug) => detail(slug);
  await get().selectProject("B");
  assert.equal(get().activeDetail.overview.slug, "B");
  await get().selectProject("A");
  assert.equal(finished, false);
  await first;
  assert.equal(get().activeDetail.overview.seriesTitle, "A");
});

test("旧目录的书架、章节和重命名不能覆盖新目录的同名书", async () => {
  const { get } = studio({
    fetchProjectList: () => delay(30, { data: [{ slug: "old" }] }),
    fetchProjectDetail: async (slug) => detail(slug),
    fetchChapterFull: () => delay(20, { data: { chapterNum: 3 } }),
    renameProjectTitle: () => delay(20, detail("A", "old")),
  });
  get().setSettingsState({ projectsDir: "old" });
  await get().selectProject("A");
  get().setActiveChapterNum(3);
  const pending = [get().refreshProjects(), get().renameProject("A", "old")];
  get().setSettingsState({ projectsDir: "new" });
  assert.equal(get().activeDetail, null);
  await get().selectProject("A");
  await Promise.all(pending);
  assert.deepEqual(get().projects, [detail("A").data.overview]);
  assert.deepEqual(get().activeDetail.chapters, []);
});

test("书架刷新失败保留原有列表并返回失败", async () => {
  const service = { fetchProjectList: async () => ({ data: [{ slug: "A" }] }) };
  const { get, messages } = studio(service);
  assert.ok(await get().refreshProjects());
  service.fetchProjectList = async () => { throw new Error("offline"); };
  assert.equal(await get().refreshProjects(), false);
  assert.deepEqual(get().projects, [{ slug: "A" }]);
  assert.deepEqual(messages, [["error", "offline"]]);
});

for (const action of ["triggerGeneralExport", "triggerExportBundle"]) {
  test(action + " 完成时不跳回旧项目", async () => {
    const receipt = () => delay(20, { data: { slug: "A" } });
    const { get } = studio({
      fetchProjectDetail: async (slug) => detail(slug),
      exportGeneralPack: receipt, exportAiCanvasBundle: receipt,
    });
    await get().selectProject("A");
    const pending = get()[action]({});
    await get().selectProject("B");
    assert.equal(await pending, null);
    assert.equal(get().busyLabel, null);
    assert.equal(get().activeDetail.overview.slug, "B");
    assert.equal(get().lastExportReceipt, null);
    assert.equal(get().lastGeneralReceipt, null);
  });
}
