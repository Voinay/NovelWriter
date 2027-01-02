/** 同一工作区内串行提交。离开项目、刷新与重复挂载时抛弃迟到的视图，不取消后台保存。 */
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { useI18n } from "../../i18n";
import { registerUnsavedGuard, unregisterUnsavedGuard } from "../../store/unsavedGuard";
import { shortFilm } from "../../services/shortFilmService";
import type { ShortFilmWorkspaceState } from "../../types/shortFilm";

export type FilmRun = (job: () => ReturnType<typeof shortFilm.read>, label: string) => Promise<boolean>;

export function useFilmWorkspace(slug: string) {
  const { t } = useI18n();
  const [view, change] = useState<ShortFilmWorkspaceState>();
  const [progress, show] = useState("");
  const [error, explain] = useState("");
  const sequence = useRef(0);
  const stamp = useRef(0);
  const locked = useRef(false);

  const run: FilmRun = useCallback(async (job, label) => {
    if (locked.current) return false;
    locked.current = true;
    const ticket = ++sequence.current;
    show(label);
    explain("");
    try {
      const {data, timestamp} = await job();
      if (ticket !== sequence.current) return false;
      if (data.slug !== slug || timestamp < stamp.current) throw new Error("作品或版本已变化，请重新读取。");
      stamp.current = timestamp;
      change(data);
      return true;
    } catch (err) {
      if (ticket === sequence.current) explain(err instanceof Error ? err.message : String(err));
      return false;
    } finally {
      if (ticket === sequence.current) {
        locked.current = false;
        show("");
      }
    }
  }, [slug]);
  const loadLabel = t("读取短片方案…", "Loading ideas…");
  // 切换显示语言不可刷新用户正在编辑的版本基线。
  const [initialLabel] = useState(loadLabel);
  useEffect(() => {
    void run(() => shortFilm.read(slug), initialLabel);
    const generation = sequence;
    return () => { ++generation.current; locked.current = false; };
  }, [slug, run, initialLabel]);

  return { view, run, progress, error, reload: () => run(() => shortFilm.read(slug), loadLabel) };
}

export function useFilmUnsaved(dirty: boolean, cached = false) {
  const { t } = useI18n();
  const guardId = useId();
  const msg = t("短片方案有未保存的修改", "This film has unsaved changes");
  useEffect(() => {
    if (!dirty) return;
    registerUnsavedGuard(`film:${guardId}`, msg, cached);
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => {
      window.removeEventListener("beforeunload", warn);
      unregisterUnsavedGuard(`film:${guardId}`);
    };
  }, [dirty, cached, msg, guardId]);
}

