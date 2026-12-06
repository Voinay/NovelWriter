/**
 * syncCastToVoiceStudio.ts —— 自动将 ⑤ 有声工坊中出现但 ④ 角色音色库尚未建档的配角（如「中介」）同步落盘。
 */

import { saveVoiceCast } from "../../services/studioService";

import type { CharacterVoiceEntry, ProjectDetail } from "../../types";
import type { AudiobookCharacter, AudiobookLine } from "../../types/audiobook";

/** 剥离角色名末尾括号注释（如「参会长（老海参）」→「参会长」），确保全称与简称互通匹配。 */
export function stripCharacterNameParen(name: string): string {
  const trimmed = name.trim();
  const base = trimmed.split(/[（(]/)[0]?.trim();
  return base || trimmed;
}

/** 在 ④ 音色库角色列表中按全名、去括号简称或旁白身份查找对应角色条目。 */
export function findMatchingVoiceEntry(
  entries: CharacterVoiceEntry[] | undefined,
  speakerName: string,
  isNarratorRole = false,
): CharacterVoiceEntry | undefined {
  if (!entries || entries.length === 0) return undefined;
  const clean = speakerName.trim();
  const base = stripCharacterNameParen(clean);
  return (
    entries.find((c) => c.name.trim() === clean) ??
    entries.find((c) => stripCharacterNameParen(c.name) === base) ??
    (isNarratorRole || clean === "旁白"
      ? entries.find((c) => c.is_narrator || c.name.trim() === "旁白")
      : undefined)
  );
}

/** 检测并补建有声剧本中缺失于 ④ 角色音色面板的说话角色，返回新增角色名列表。 */
export async function syncMissingAudiobookSpeakers(
  detail: ProjectDetail,
  characters: AudiobookCharacter[],
  lines: AudiobookLine[],
  applyUpdatedDetail: (next: ProjectDetail, timestamp: number) => void,
): Promise<string[]> {
  const existing = detail.voiceCast?.characters ?? [];
  const existingNames = new Set(existing.map((c) => c.name.trim()));
  const existingBases = new Set(existing.map((c) => stripCharacterNameParen(c.name)));
  for (const sheet of detail.styledAssets?.character_sheets ?? []) {
    const base = stripCharacterNameParen(sheet.name);
    if (base) existingBases.add(base);
    for (const al of sheet.aliases ?? []) {
      if (al.trim()) existingNames.add(al.trim());
    }
  }
  const missing: CharacterVoiceEntry[] = [];

  for (const ch of characters) {
    const name = ch.name.trim();
    const base = stripCharacterNameParen(name);
    if (!name || existingNames.has(name) || existingBases.has(base)) continue;
    if (ch.role === "narrator" || name === "旁白") continue;

    const isFemale = ch.gender === "female";
    const sample =
      lines.find((l) => l.speaker === name && !l.sfxOnly && l.text.trim().length >= 4)?.text.trim() ??
      `你好，我是${name}，这段用来定一下我的声音质感。`;
    const cid = `char-ab-${existing.length + missing.length + 1}`;
    const designPrompt = isFemale
      ? "一位声音清脆明亮的年轻女性，使用标准普通话，语速轻快，语气自然亲切。"
      : "一位声音清晰沉稳的年轻男性，使用标准普通话，语速适中，语气自然真诚。";

    missing.push({
      character_id: cid,
      name,
      role: ch.role === "protagonist" ? "主角" : "纯发声配角（来自有声章节）",
      gender: ch.gender || "male",
      voice_only: true,
      dialect_tag: "中文·普通话",
      language_or_dialect: "中文·普通话",
      voice_design_prompt: designPrompt,
      doubao_tts_2_0: {
        voice_id: isFemale
          ? "zh_female_shuangkuaisisi_emo_v2_mars_bigtts"
          : "zh_male_yangguangqingnian_emo_v2_mars_bigtts",
        voice_label: isFemale ? "爽快思思" : "清爽阳光青年",
        speed: 1.0,
      },
      minimax_speech_2_8: {
        voice_id: isFemale ? "female-chengshu" : "male-qn-qingse",
        voice_label: isFemale ? "成熟女声" : "青年男声",
        speed: 1.0,
        emotion: "neutral",
      },
      voice_samples: {
        primary_timbre: {
          clip_id: `voice-${cid}-timbre`,
          kind: "timbre",
          label: "主干参考声纹",
          minimax_emotion: "neutral",
          vocal_bracket: "（人声自然清晰，中文·普通话口音）",
          transcript: sample.slice(0, 60),
        },
        emotion_clips: [],
      },
    });
    existingNames.add(name);
  }

  if (missing.length === 0) return [];

  const { data, timestamp } = await saveVoiceCast(detail.overview.slug, {
    ...detail.voiceCast,
    narrator_enabled: detail.voiceCast?.narrator_enabled ?? true,
    characters: [...existing, ...missing],
  });
  applyUpdatedDetail(data, timestamp);
  return missing.map((m) => m.name);
}
