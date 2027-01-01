/** 审读页默认只读正文。按需展开当时的试读依据和另一稿，避免误把历史判断当成现稿批准。 */
import { useI18n } from "../../i18n";
import type { ShortRead } from "../../types/shortRead";

export function ShortReadNote({ record }: { record: ShortRead }) {
  const { t } = useI18n();
  return (
    <details className="rounded-lg border border-[var(--studio-border)] px-4 py-2 text-sm">
      <summary className="cursor-pointer font-semibold">
        {record.quick ? t("看写作参考", "Writing techniques") : record.other
          ? t("看选稿理由和另一稿", "Why this draft and the alternative")
          : t("看试读意见", "Reader feedback")}
      </summary>
      <p className="mt-3 text-xs text-[var(--studio-text-muted)]">
        {record.quick
          ? t("直接写稿时提供给作者的参考，未进行试读。", "Guidance for the first draft. Quick mode skips review.")
          : t("立项时的试读记录。后续修改不会更新这条意见。", "This note refers to the original submission.")}
      </p>
      {record.tools?.length ? <p className="mt-2 text-xs">{t("自动匹配的手法", "Suggested techniques")} · {record.tools.join(" · ")}</p> : null}
      {record.tied && <p className="mt-2">{t("两稿难分，沿用首稿。", "Tied. The first draft was retained.")}</p>}
      {record.reason && <p className="mt-2 whitespace-pre-wrap break-words">{record.reason}</p>}
      {record.other && (
        <section className="mt-4 border-t border-[var(--studio-border)] pt-3">
          <h4 className="text-xs font-semibold">
            {t("另一稿 · 只读", "Other draft · read only")}
            {record.other.title && <span className="ml-2">{record.other.title}</span>}
          </h4>
          {record.other.tools?.length ? <p className="mt-2 text-xs">{t("自动匹配的手法", "Suggested techniques")} · {record.other.tools.join(" · ")}</p> : null}
          <p className="mt-3 whitespace-pre-wrap break-words leading-relaxed">{record.other.text}</p>
        </section>
      )}
    </details>
  );
}
