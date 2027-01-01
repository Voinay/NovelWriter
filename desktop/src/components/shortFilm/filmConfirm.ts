/** 短片工作台的应用内确认。部分桌面 WebView 会静默拒绝 window.confirm。 */
import { getUnsavedEditGuard } from "../../store/unsavedGuard";

type Translate = (zh: string, en: string) => string;

export function confirmFilm(t: Translate, message: string): Promise<boolean> {
  return new Promise(resolve => {
    const dialog = document.createElement("dialog");
    dialog.className = "ui-card m-auto p-5 max-w-sm text-sm shadow-xl backdrop:bg-black/40";
    dialog.style.color = "var(--studio-text)";
    dialog.style.backgroundColor = "var(--studio-bg)";
    dialog.style.width = "min(90vw, 26rem)";
    dialog.setAttribute("aria-label", t("请确认", "Please confirm"));
    const content = document.createElement("p");
    content.textContent = message;
    content.className = "leading-6 whitespace-pre-wrap break-words";
    const actions = document.createElement("div");
    actions.className = "flex justify-end gap-3 mt-5";
    const button = (label: string, accept: boolean) => {
      const item = document.createElement("button");
      item.type = "button";
      item.className = accept ? "ui-btn ui-btn--primary" : "ui-btn";
      item.textContent = label;
      item.onclick = () => dialog.close(accept ? "ok" : "cancel");
      actions.append(item);
    };
    button(t("取消", "Cancel"), false);
    button(t("确认继续", "Continue"), true);
    dialog.append(content, actions);
    dialog.onclose = () => {
      dialog.remove();
      resolve(dialog.returnValue === "ok");
    };
    document.body.append(dialog);
    dialog.showModal();
  });
}

export function confirmFilmNavigation(t: Translate, label: string) {
  if (!getUnsavedEditGuard()) return true;
  return confirmFilm(t, t(
    "还有修改未保存。" + label + "会放弃本页未保存的修改，继续吗？",
    "You have unsaved changes. Discard them before " + label + "?"
  ));
}
