/**
 * bgmModelRouting.ts —— 统一五大家族（Google Lyria / Suno / MiniMax / ACE-Step / YuE）的路由与默认底曲工厂。
 */

import type { MaskedMusicSettings, MusicDirection } from "../../types";

export type MusicModelFamily = "happyshrimp" | "lyria" | "suno" | "minimax" | "ace_step" | "yue";

export interface ModelFamilyMeta {
  id: MusicModelFamily;
  label: string;
  defaultModel: string;
  compileProtocol: string;
  webLabel: string;
  webHint: string;
  directHint: string;
}

export interface DirectRouteOption {
  key: string;
  kind: "google_ai_studio" | "cloud" | "local";
  endpointId?: string;
  defaultModel: string;
  label: string;
}

export const MUSIC_MODEL_FAMILIES: ModelFamilyMeta[] = [
  {
    id: "happyshrimp",
    label: "HappyShrimp 官网",
    defaultModel: "happyshrimp-2.0",
    compileProtocol: "auto",
    webLabel: "HappyShrimp 官网",
    webHint: "直接使用个人 HappyShrimp 官网账号登录、免费报价并消耗个人会员额度生成音乐。",
    directHint: "通过系统浏览器 PKCE 回环登录你自己的 HappyShrimp 官网账号（国内站 / 海外站），先报价确认再生成。",
  },
  {
    id: "lyria",
    label: "Google Lyria",
    defaultModel: "lyria-4",
    compileProtocol: "lyria_gemini",
    webLabel: "Google Flow Music (EN)",
    webHint: "自动转译为纯英文 Style、Settings、参考音色与歌词，适配 Google Flow Music 网页端（免费每日额度 + 支持上传参考人声）。",
    directHint: "支持 Google AI Studio 直连（自动复用 Gemini Key，可自由改版本号如 lyria-4 / lyria-3.5）或任意已配置的中转/第三方 API。",
  },
  {
    id: "suno",
    label: "Suno",
    defaultModel: "chirp-v6",
    compileProtocol: "suno",
    webLabel: "Suno 网页版",
    webHint: "按 Suno 原生 [Verse]/[Chorus] 标签与 Style Prompt 格式化，复制去 Suno 官网生成后上传回本书。",
    directHint: "调用你在音乐引擎设置中配置的 Suno 中转站（APIMart / LibAPI / NewAPI 等）。",
  },
  {
    id: "minimax",
    label: "MiniMax",
    defaultModel: "music-2.6",
    compileProtocol: "minimax",
    webLabel: "MiniMax / 海螺音乐",
    webHint: "按 MiniMax Music 结构化词曲格式整理，支持直接复制去海螺音乐网页端生成后回传。",
    directHint: "调用你在音乐引擎设置中配置的 MiniMax 官方或中转 API。",
  },
  {
    id: "ace_step",
    label: "ACE-Step",
    defaultModel: "ace-step-1.5",
    compileProtocol: "ace_step",
    webLabel: "ACE-Step 网页端 / 开源 WebUI",
    webHint: "输出逗号短标签 + 英文结构歌词 + 角色 20s 干声路径，支持去网页端或开源 WebUI 生成后回传。",
    directHint: "支持在线 API（ACEMusic / 中转站）与本地小模型直连（mlx-serve / 本地 ACE-Step 服务）。",
  },
  {
    id: "yue",
    label: "YuE",
    defaultModel: "yue",
    compileProtocol: "yue",
    webLabel: "YuE 开源本地 / 外部工具",
    webHint: "输出 YuE 专用流派 Token 与结构化段落歌词，方便在外部 YuE 环境运行后上传成品。",
    directHint: "连接本地部署的 YuE 音乐推理服务（或已配置的兼容中转端点）。",
  },
];

function matchesCloudFamily(family: MusicModelFamily, protocol: string, name: string, model: string): boolean {
  const proto = protocol.toLowerCase();
  if (proto === "auto" || proto === "openai_audio") return true;
  const hay = `${proto} ${name} ${model}`.toLowerCase();
  if (family === "lyria") return hay.includes("lyria") || hay.includes("gemini");
  if (family === "suno") return hay.includes("suno") || hay.includes("chirp");
  if (family === "minimax") return hay.includes("minimax") || hay.includes("hailuo");
  if (family === "ace_step") return hay.includes("ace");
  if (family === "yue") return hay.includes("yue");
  return false;
}

function matchesLocalFamily(family: MusicModelFamily, engine: string, model: string): boolean {
  const hay = `${engine} ${model}`.toLowerCase();
  if (hay.includes("custom") || hay.includes("generic") || hay.includes("diffrhythm") || hay.includes("heartmula")) {
    return true;
  }
  if (family === "ace_step") return hay.includes("ace") || hay.includes("mlx");
  if (family === "yue") return hay.includes("yue");
  if (family === "minimax") return hay.includes("mlx") || hay.includes("minimax");
  return false;
}

export function resolveDirectRoutes(
  family: MusicModelFamily,
  cfg: MaskedMusicSettings | null,
): DirectRouteOption[] {
  const routes: DirectRouteOption[] = [];
  if (family === "lyria") {
    const keyTag = cfg?.googleAiStudioKeyConfigured ? "已复用 Gemini Key" : "需在设置填 Gemini Key";
    routes.push({
      key: "google_ai_studio",
      kind: "google_ai_studio",
      defaultModel: "lyria-4",
      label: `✨ Google AI Studio 官方直连（${keyTag}）`,
    });
  }
  if (cfg) {
    for (const ep of cfg.cloudEndpoints) {
      if (matchesCloudFamily(family, ep.protocol, ep.name, ep.model)) {
        routes.push({
          key: `cloud:${ep.id}`,
          kind: "cloud",
          endpointId: ep.id,
          defaultModel: ep.model || MUSIC_MODEL_FAMILIES.find((m) => m.id === family)?.defaultModel || "",
          label: `☁️ ${ep.name}${ep.model ? ` (${ep.model})` : ""}`,
        });
      }
    }
    if (cfg.local.enabled && matchesLocalFamily(family, cfg.local.engine, cfg.local.model)) {
      const mText = cfg.local.model ? ` · ${cfg.local.model}` : ` (${cfg.local.serverUrl})`;
      routes.push({
        key: "local",
        kind: "local",
        defaultModel: cfg.local.model || MUSIC_MODEL_FAMILIES.find((m) => m.id === family)?.defaultModel || "",
        label: `🖥️ 本地小模型 · ${cfg.local.engine}${mText}`,
      });
    }
  }
  return routes;
}

export function createDefaultBgmBed(dir: MusicDirection, nextIdx: number) {
  const styleAnchor = dir.musical_dna?.style_anchor_en ?? dir.direction_name;
  return {
    track_id: `bgm-dir${dir.direction_id.toLowerCase()}-bed-${String(nextIdx).padStart(2, "0")}`,
    title: `新增纯音乐底曲 ${nextIdx}`,
    usage_scenario: "悬疑/反转/日常铺底",
    bpm: dir.musical_dna?.default_bpm ?? 104,
    dialogue_ducking_db: -16,
    suno_api: {
      payload: {
        model: "chirp-v6",
        customMode: true,
        instrumental: true,
        title: `新增纯音乐底曲 ${nextIdx}`,
        style: styleAnchor,
        prompt: "[Instrumental]",
      },
    },
    minimax_music_api: {
      payload: {
        model: "music-01",
        is_instrumental: true,
        prompt: styleAnchor,
        lyrics: "[Intro]\n##\n[Main Groove]",
      },
    },
  };
}
