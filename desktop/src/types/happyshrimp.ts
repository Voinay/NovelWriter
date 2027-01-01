/**
 * happyshrimp.ts —— HappyShrimp 官网账号非官方授权与 MVP 音乐生成接口类型定义。
 *
 * 安全边界：前端仅接收脱敏后的账号、会员、积分、报价与任务状态，永不接触访问令牌或刷新令牌。
 */

export type HappyShrimpRegion = "cn" | "global";

export interface HappyShrimpProfile {
  id: string;
  appId: string;
  nickname: string;
}

export interface HappyShrimpLimits {
  tier: string;
  cliGenerationAllowed: boolean;
  maxBatchSize: number;
  wavDownloadAllowed: boolean;
  maxConcurrentGenerations?: number | null;
  activeGenerationCount?: number | null;
}

export interface HappyShrimpModelInfo {
  id: string;
  name: string;
  versionId: string;
  status: string;
  defaultSelected: boolean;
}

export interface HappyShrimpStatusView {
  region: HappyShrimpRegion;
  activeRegion?: HappyShrimpRegion | null;
  signedIn: boolean;
  pendingLogin: boolean;
  pendingAuthUrl?: string | null;
  webOrigin: string;
  profile?: HappyShrimpProfile | null;
  limits?: HappyShrimpLimits | null;
  creditsBalance?: number | null;
  models: HappyShrimpModelInfo[];
  storageBackend: string;
  notice?: string | null;
}

export interface HappyShrimpMusicInput {
  region: HappyShrimpRegion;
  prompt: string;
  instrumental: boolean;
  batchSize?: number;
  model?: string;
  lyrics?: string;
  title?: string;
  style?: string;
  negativeTags?: string;
  vocalGender?: string;
  styleWeight?: number;
  weirdness?: number;
}

export interface HappyShrimpQuote {
  region: HappyShrimpRegion;
  model: string;
  versionId: string;
  batchSize: number;
  price: number;
  originalPrice?: number | null;
  unitPrice?: number | null;
  generationMode?: string | null;
  balance?: number | null;
  sufficientCredits: boolean;
}

export interface HappyShrimpSong {
  songId: string;
  title: string;
  status: string;
  durationMs?: number | null;
  modelVersion?: string | null;
  errorCode?: string | null;
}

export interface HappyShrimpGeneration {
  generationId: string;
  status: string;
  batchSize: number;
  title?: string | null;
  gmtCreated?: string | null;
  allSettled?: boolean | null;
  errorCode?: string | null;
  traceId?: string | null;
  songIds: string[];
  songs: HappyShrimpSong[];
}

export interface HappyShrimpHistoryPage {
  items: HappyShrimpGeneration[];
  nextCursor?: string | null;
}
