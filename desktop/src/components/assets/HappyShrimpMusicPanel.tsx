/**
 * HappyShrimpMusicPanel.tsx —— HappyShrimp 官网账号音乐生成 MVP 面板（登录 → 免费报价 → 明确确认 → 生成 → 轮询 → 下载）。
 *
 * 计费安全不变量：
 * 1. 任何参数变动立即清空旧报价，强迫先执行免费报价再确认扣费；
 * 2. 提交生成传入 `maxCredits = quote.price` 做客户端上限保护，绝不静默重试创建接口。
 */
import React, { useEffect, useRef, useState, useSyncExternalStore } from "react";
import { Calculator, CircleAlert, ExternalLink, Loader2, Sparkles } from "lucide-react";
import { HappyShrimpAccountCard } from "../modals/HappyShrimpAccountCard";
import { HappyShrimpFormFields } from "./HappyShrimpFormFields";
import { HappyShrimpTaskCard } from "./HappyShrimpTaskCard";
import {
  downloadHappyShrimpSongToProject,
  generateHappyShrimpMusic,
  listHappyShrimpHistory,
  pollHappyShrimpTask,
  quoteHappyShrimpMusic,
} from "../../services/happyshrimpService";
import { useStudioStore } from "../../store/useStudioStore";
import type {
  HappyShrimpGeneration,
  HappyShrimpStatusView,
} from "../../types/happyshrimp";
import type { GeneratedMusicTrack, MusicPromptIntent } from "../../types/music";
import { buildHappyShrimpMusicInput, compileHappyShrimpPrompt, serializeHappyShrimpMusicInput, MAX_HAPPYSHRIMP_PROMPT_LENGTH } from "./HappyShrimpPromptCompiler";
import { beginSubmission, finishSubmission, observeSubmissions, submission, classifySubmitError, createAccountSnapshot, createBoundQuote, getAccountScopeKey, isBoundQuoteMatching, type HappyShrimpBoundQuote } from "./HappyShrimpGuard";
interface HappyShrimpMusicPanelProps {
  slug: string;
  trackId: string;
  intent: MusicPromptIntent;
  onGenerated: (track: GeneratedMusicTrack) => void;
}
export const HappyShrimpMusicPanel: React.FC<HappyShrimpMusicPanelProps> = (props) => {
  const [account, setAccount] = useState<HappyShrimpStatusView | null>(null);
  return <div className="space-y-3 text-xs">
    <HappyShrimpAccountCard modalOpen compact onStatusChange={setAccount} />
    {account && <MusicForm key={JSON.stringify([props.slug,props.trackId,getAccountScopeKey(account)])} {...props} account={account}/>}
  </div>;
};
function MusicForm({slug, trackId, intent, onGenerated, account}: HappyShrimpMusicPanelProps & {account:HappyShrimpStatusView}) {
  const pushToast = useStudioStore(s => s.pushToast);
  const epoch = useRef(0);
  const pollId = useRef(0);
  const quoteId = useRef(0);
  const scope = getAccountScopeKey(account);
  const status = useSyncExternalStore(observeSubmissions, () => submission(scope));
  const unknown = status === "unknown";
  const submitting = status === "pending";
  const [model, setModel] = useState("happyshrimp-2.0");
  const [instrumental, setInstrumental] = useState(intent.isInstrumental);
  const [batchSize, setBatchSize] = useState(1);
  const [seconds, setSeconds] = useState<string>();
  const [custom, setPrompt] = useState<string>();
  const prompt = custom ?? compileHappyShrimpPrompt({...intent, isInstrumental:instrumental, durationSec: seconds == null ? intent.durationSec : Number(seconds)});
  const [titleEdit, setTitle] = useState<string>();
  const [styleEdit, setStyle] = useState<string>();
  const [lyricsEdit, setLyrics] = useState<string>();
  const [vocalGender, setVocalGender] = useState("");
  const [negativeTags, setNegativeTags] = useState("");
  const [styleWeight, setStyleWeight] = useState("");
  const [weirdness, setWeirdness] = useState("");
  const [showAdvanced, setShowAdvanced] = useState(false);
  const title = titleEdit ?? intent.title;
  const style = styleEdit ?? intent.styleDescription;
  const lyrics = lyricsEdit ?? intent.lyrics;
  const [bound, setQuote] = useState<HappyShrimpBoundQuote | null>(null);
  const [quoting, setQuoting] = useState(false);
  const [errorMsg, setErrorMsg] = useState<string | null>(null);
  const [task, setTask] = useState<HappyShrimpGeneration | null>(null);
  const [polling, setPolling] = useState(false);
  const [downloadingSongId, setDownloadingSongId] = useState<string | null>(null);
  const [historyOpen, setHistoryOpen] = useState(false);
  const [historyLoading, setHistoryLoading] = useState(false);
  const [historyItems, setHistoryItems] = useState<HappyShrimpGeneration[]>([]);
  const pollTimerRef = useRef<number | null>(null);
  useEffect(() => () => {
    epoch.current++; pollId.current++; quoteId.current++;
    if (pollTimerRef.current !== null) window.clearTimeout(pollTimerRef.current);
  }, []);
  useEffect(() => {
    const first = account?.models.find((m) => m.defaultSelected)?.id ?? account?.models[0]?.id;
    if (first && !account?.models.some((m) => m.id === model)) setModel(first);
  }, [account?.models, model]);
  const invalidateQuote = () => {
    quoteId.current++;
    setQuoting(false);
    setQuote(null);
    setErrorMsg(null);
  };
  const { region } = account;
  const snapshot = createAccountSnapshot(account);
  const isMember = snapshot?.profileId && snapshot.cliGenerationAllowed;
  const input = buildHappyShrimpMusicInput({model, instrumental, batchSize, prompt, lyrics, title, style,
    negativeTags, vocalGender, styleWeight, weirdness}, region);
  const fingerprint = serializeHappyShrimpMusicInput(input);
  const quote = isBoundQuoteMatching(bound, fingerprint, snapshot) ? bound?.quote : null;
  useEffect(() => {
    quoteId.current++;
    setQuote(null);
    setQuoting(false);
  }, [fingerprint, isMember, status]);
  const stopPolling = () => {
    pollId.current++;
    setPolling(false);
    if (pollTimerRef.current !== null) {
      window.clearTimeout(pollTimerRef.current);
      pollTimerRef.current = null;
    }
  };

  const pollOnce = async (genId: string, autoContinue: boolean) => {
    const id = ++pollId.current;
    try {
      const { data } = await pollHappyShrimpTask(region, genId);
      if (id !== pollId.current) return;
      setTask(data);
      const active = data.status === "PENDING" || data.status === "RUNNING";
      if (autoContinue && active) {
        pollTimerRef.current = window.setTimeout(() => { void pollOnce(genId, true); }, 3000);
      } else {
        setPolling(false);
      }
    } catch (err) {
      if (id !== pollId.current) return;
      setPolling(false);
      setErrorMsg(err instanceof Error ? err.message : String(err));
    }
  };

  const handleQuote = async () => {
    if (!snapshot || submission(scope)) return;
    const id = ++quoteId.current;
    if (Array.from(input.prompt).length > MAX_HAPPYSHRIMP_PROMPT_LENGTH) {
      setErrorMsg("提示词超过 5000 字，请手动精简。不会自动截断。");
      return;
    }
    if (!prompt.trim()) {
      setErrorMsg("请先填写音乐提示词（prompt 必填）。");
      return;
    }
    setQuoting(true);
    setErrorMsg(null);
    setQuote(null);
    try {
      const { data } = await quoteHappyShrimpMusic(input);
      if (id === quoteId.current) setQuote(createBoundQuote({quote:data,canonicalInput:input,accountSnapshot:snapshot}));
    } catch (err) {
      if (id === quoteId.current) setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      if (id === quoteId.current) setQuoting(false);
    }
  };

  const handleGenerate = async () => {
    if (submission(scope)) return;
    if (!quote || !bound) {
      setErrorMsg("请先点击「免费查询报价」，确认总积分后再提交生成。");
      return;
    }
    if (!quote.sufficientCredits) {
      setErrorMsg("当前积分余额不足，请先前往 HappyShrimp 官网补充积分。");
      return;
    }
    if (!beginSubmission(scope)) return;
    const id = epoch.current;
    setQuote(null);
    setErrorMsg(null);
    stopPolling();
    try {
      const { data } = await generateHappyShrimpMusic(bound.canonicalInput, quote.price, bound.accountSnapshot.profileId, quote.versionId);
      finishSubmission(scope);
      if (id !== epoch.current) return;
      setTask(data);
      setQuote(null);
      setPolling(true);
      pushToast("success", `任务已提交（${data.generationId}），正在轮询生成进度…`);
      pollTimerRef.current = window.setTimeout(() => { void pollOnce(data.generationId, true); }, 2500);
    } catch (err) {
      const failure = classifySubmitError(err);
      finishSubmission(scope, failure.outcomeUnknown);
      if (id !== epoch.current) return;
      setHistoryOpen(false);
      setErrorMsg(failure.message);

    }
  };

  const handleToggleHistory = async () => {
    if (historyOpen) {
      setHistoryOpen(false);
      return;
    }
    setHistoryLoading(true);
    setErrorMsg(null);
    try {
      const { data } = await listHappyShrimpHistory(region, 12);
      setHistoryItems(data.items);
      setHistoryOpen(true);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setHistoryLoading(false);
    }
  };

  const handleDownloadSong = async (songId: string, songTitle: string, format: "MP3" | "WAV") => {
    const id = epoch.current;
    setDownloadingSongId(songId);
    setErrorMsg(null);
    try {
      const { data } = await downloadHappyShrimpSongToProject({
        region,
        slug,
        trackId,
        title: songTitle || title || intent.title,
        songId,
        format,
      });
      if (id !== epoch.current) return;
      onGenerated(data);
      pushToast("success", `已下载 ${format} 至本地版本列表（${data.relPath}）`);
    } catch (err) {
      setErrorMsg(err instanceof Error ? err.message : String(err));
    } finally {
      setDownloadingSongId(null);
    }
  };

  const modelChoices = account?.models.length ? account.models.map((m) => m.id) : ["happyshrimp-2.0"];

  return (
    <div className="space-y-3 text-xs">


      <div className="rounded-lg border border-[var(--studio-border)] bg-[var(--studio-elevated)] p-3 space-y-2.5">
        <label className="flex items-center gap-2">目标秒数
          <input className="ui-input w-24" type="number" min="1" value={seconds ?? intent.durationSec ?? ""}
            disabled={custom !== undefined} onChange={e => {setSeconds(e.target.value); invalidateQuote();}} />
          {custom == null ? "写入提示词，实际长度以成品为准" : "手改提示词优先，时长请在文中修改"}
        </label>
        <HappyShrimpFormFields
          model={model}
          modelChoices={modelChoices}
          batchSize={batchSize}
          instrumental={instrumental}
          prompt={prompt}
          lyrics={lyrics}
          title={title}
          style={style}
          negativeTags={negativeTags}
          vocalGender={vocalGender}
          styleWeight={styleWeight}
          weirdness={weirdness}
          showAdvanced={showAdvanced}
          onModelChange={(v) => { setModel(v); invalidateQuote(); }}
          onBatchSizeChange={(v) => { setBatchSize(v); invalidateQuote(); }}
          onInstrumentalChange={(v) => { setInstrumental(v); invalidateQuote(); }}
          onPromptChange={(v) => { setPrompt(v); invalidateQuote(); }}
          onLyricsChange={(v) => { setLyrics(v); invalidateQuote(); }}
          onTitleChange={(v) => { setTitle(v); invalidateQuote(); }}
          onStyleChange={(v) => { setStyle(v); invalidateQuote(); }}
          onNegativeTagsChange={(v) => { setNegativeTags(v); invalidateQuote(); }}
          onVocalGenderChange={(v) => { setVocalGender(v); invalidateQuote(); }}
          onStyleWeightChange={(v) => { setStyleWeight(v); invalidateQuote(); }}
          onWeirdnessChange={(v) => { setWeirdness(v); invalidateQuote(); }}
          onToggleAdvanced={() => setShowAdvanced((v) => !v)}
        />

        {unknown && <div role="alert">提交结果未知，请先查看最近任务并核对扣费。
          {historyOpen && !historyLoading && <button className="ui-btn" type="button" onClick={() => { if (submission(scope) === "unknown") finishSubmission(scope); }}>已核查，允许重新报价</button>}
        </div>}
        {quote && (
          <div className="rounded-md border border-[var(--studio-accent)] bg-[var(--studio-surface)] p-2.5 space-y-1.5 text-[11px]">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <span>
                本次报价（<strong>{quote.region === "cn" ? "国内站" : "海外站"}</strong> · {quote.model} · {quote.batchSize} 首）：
                <strong className="text-[var(--studio-accent)] ml-1">{quote.price} 积分</strong>
                {typeof quote.originalPrice === "number" && quote.originalPrice > quote.price && (
                  <span className="line-through text-[var(--studio-text-muted)] ml-1">{quote.originalPrice}</span>
                )}
              </span>
              <span>当前余额：<strong>{typeof quote.balance === "number" ? `${quote.balance} 积分` : "未知"}</strong></span>
            </div>
            {!quote.sufficientCredits && (
              <div className="flex items-center justify-between text-[var(--studio-danger)]">
                <span>{quote.balance == null ? "余额未知，暂不能提交。请重新报价。" : "余额不足，无法提交生成。"}</span>
                <a href={account?.webOrigin || "https://www.happyshrimp.cn"} target="_blank" rel="noreferrer" className="underline inline-flex items-center gap-1">
                  前往官网充值 <ExternalLink className="w-3 h-3" />
                </a>
              </div>
            )}
          </div>
        )}

        {errorMsg && (
          <div role="alert" className="flex items-start gap-1.5 text-[11px] text-[var(--studio-danger)]">
            <CircleAlert className="w-3.5 h-3.5 shrink-0 mt-0.5" />
            <span className="break-words">{errorMsg}</span>
          </div>
        )}

        <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
          <button type="button" disabled={unknown || !isMember || quoting || submitting} onClick={() => void handleQuote()} className="ui-btn text-xs">
            {quoting ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Calculator className="w-3.5 h-3.5" />}
            <span>{quoting ? "查询报价中..." : "1. 免费查询报价"}</span>
          </button>
          <button
            type="button"
            disabled={unknown || !isMember || !quote || !quote.sufficientCredits || submitting}
            onClick={() => void handleGenerate()}
            className="ui-btn ui-btn--primary text-xs px-4"
          >
            {submitting ? <Loader2 className="w-3.5 h-3.5 animate-spin" /> : <Sparkles className="w-3.5 h-3.5" />}
            <span>{submitting ? "正在提交生成..." : quote ? `2. 确认扣 ${quote.price} 积分并生成` : "2. 请先查询报价"}</span>
          </button>
        </div>
      </div>

      {account?.signedIn && (
        <HappyShrimpTaskCard
          task={task}
          polling={polling}
          wavAllowed={Boolean(account.limits?.wavDownloadAllowed)}
          downloadingSongId={downloadingSongId}
          historyOpen={historyOpen}
          historyLoading={historyLoading}
          historyItems={historyItems}
          onPollNow={() => { if (task) { stopPolling(); setPolling(true); void pollOnce(task.generationId, false); } }}
          onStopPolling={stopPolling}
          onDownloadSong={(sid, stitle, fmt) => void handleDownloadSong(sid, stitle, fmt)}
          onToggleHistory={() => void handleToggleHistory()}
          onPickHistoryTask={(gid) => {
            stopPolling();
            setHistoryOpen(false);
            setPolling(true);
            void pollOnce(gid, true);
          }}
        />
      )}
    </div>
  );
};
