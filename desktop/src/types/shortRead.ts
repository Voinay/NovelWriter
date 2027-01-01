/** 短作品立项时的只读试读结论。另一稿仅供查看，不能沿用主稿的批准状态。 */
export interface ShortRead {
  reason: string;
  quick?: boolean;
  tools?: string[];
  tied: boolean;
  other?: { title?: string | null; text: string; tools?: string[] } | null;
}
