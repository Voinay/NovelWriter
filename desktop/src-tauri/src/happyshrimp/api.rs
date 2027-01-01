//! HappyShrimp MVP 业务接口：会员与积分查询、模型版本解析、免费报价与受控生成提交。
//!
//! 安全与防重复扣费不变量：
//! 1. 提交生成前必须核对会员资格、获取最新报价、校验客户端 `max_credits` 上限并预检积分余额；
//! 2. `cli/generation/create` 严禁静默自动重试，若返回不确定错误一律报 `SUBMIT_OUTCOME_UNKNOWN`。

use serde_json::{json, Map, Value};

use crate::happyshrimp::client::HappyShrimpClient;
use crate::happyshrimp::{
    hs_error, json_id_to_string, normalize_model_version, HappyShrimpErrorKind,
    HappyShrimpGeneration, HappyShrimpLimits, HappyShrimpModelInfo, HappyShrimpMusicInput,
    HappyShrimpQuote, HAPPYSHRIMP_DEFAULT_MODEL,
};
use crate::response::AppResult;

/// 查询会员等级与生成权益（FREE 账号明确返回 `cli_generation_allowed = false`）。
pub async fn fetch_membership_limits(client: &HappyShrimpClient) -> AppResult<HappyShrimpLimits> {
    let reply = client
        .call_authed("generation/membership-limits", None, false)
        .await?;
    let tier = reply.data.get("tier").and_then(Value::as_str).unwrap_or("").trim().to_ascii_uppercase();
    if tier == "FREE" {
        return Ok(HappyShrimpLimits {
            tier, cli_generation_allowed: false, max_batch_size: 0,
            wav_download_allowed: false, max_concurrent_generations: Some(0), active_generation_count: None,
        });
    }
    if tier != "STANDARD" && tier != "PRO" {
        return Err(hs_error(HappyShrimpErrorKind::NetworkOrService, "无法确认 HappyShrimp 会员状态，请稍后刷新重试。"));
    }
    let max_concurrent = reply.data.get("maxConcurrentGenerations").and_then(Value::as_u64).map(|v| v as u32);
    Ok(HappyShrimpLimits {
        tier, cli_generation_allowed: true, max_batch_size: 4, wav_download_allowed: true,
        max_concurrent_generations: max_concurrent, active_generation_count: None,
    })
}

/// 查询当前站点可用积分余额（免费接口，不扣积分）。
pub async fn fetch_credits_balance(client: &HappyShrimpClient) -> AppResult<f64> {
    let reply = client.call_authed("credits/query", None, false).await?;
    if let Some(n) = reply.data.as_f64().filter(|v| v.is_finite()) {
        return Ok(n);
    }
    if let Some(n) = reply
        .data
        .get("balance")
        .or_else(|| reply.data.get("credits"))
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite())
    {
        return Ok(n);
    }
    Err(hs_error(
        HappyShrimpErrorKind::NetworkOrService,
        "积分余额接口返回格式异常。",
    ))
}

/// 查询当前站点音乐模型目录并提取 `versionId`（对齐官方 CLI 0.1.0 `generation/versions`）。
pub async fn list_models(
    client: &HappyShrimpClient,
    available_only: bool,
) -> AppResult<Vec<HappyShrimpModelInfo>> {
    let reply = client.call_authed("generation/versions", None, false).await?;
    let versions = reply.data.get("versions").and_then(Value::as_array)
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::NetworkOrService, "模型列表响应缺少 versions 字段"))?;
    let mut out = Vec::new();
    for item in versions {
        let status = item.get("status").and_then(Value::as_str).unwrap_or("").trim().to_string();
        let active = status == "ONLINE" || status == "ACTIVE";
        if available_only && !active { continue; }
        let Some(version_id) = item.get("versionId").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) else { continue; };
        let normalized = item.pointer("/extra/modelVersion").and_then(Value::as_str).and_then(normalize_model_version)
            .or_else(|| item.get("displayName").and_then(Value::as_str).and_then(normalize_model_version))
            .or_else(|| item.get("abbrDisplayName").and_then(Value::as_str).and_then(normalize_model_version));
        let Some(model_name) = normalized else { continue; };
        out.push(HappyShrimpModelInfo {
            id: model_name.clone(), name: model_name.clone(), version_id: version_id.to_string(),
            status, default_selected: active && model_name == HAPPYSHRIMP_DEFAULT_MODEL,
        });
    }
    Ok(out)
}

fn require_member(limits: &HappyShrimpLimits, web_origin: &str) -> AppResult<()> {
    if !limits.cli_generation_allowed {
        return Err(hs_error(
            HappyShrimpErrorKind::MembershipRequired,
            format!(
                "当前账号为 {} 方案，桌面端直连生成与下载需要 Standard 或 Pro 会员。请前往 {} 升级会员。",
                limits.tier, web_origin
            ),
        ));
    }
    Ok(())
}

/// 校验 MVP 创作入参并构建发送给 `generation/price` 与 `cli/generation/create` 的标准请求体。
pub fn build_generation_payload(
    input: &HappyShrimpMusicInput,
    version_id: &str,
) -> AppResult<(String, u32, Value)> {
    let prompt = input.prompt.trim();
    if prompt.is_empty() {
        return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "请填写音乐提示词（prompt 必填）。"));
    }
    if prompt.chars().count() > 5000 {
        return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "音乐提示词长度不能超过 5000 字符。"));
    }
    let batch_size = input.batch_size.unwrap_or(1);
    if !(1..=4).contains(&batch_size) {
        return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "单次生成首数（batchSize）必须在 1 到 4 之间。"));
    }
    let model_raw = input
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(HAPPYSHRIMP_DEFAULT_MODEL);
    let model = normalize_model_version(model_raw).ok_or_else(|| {
        hs_error(
            HappyShrimpErrorKind::InvalidArgument,
            format!("无效的模型名称 '{model_raw}'，请使用如 {HAPPYSHRIMP_DEFAULT_MODEL}。"),
        )
    })?;

    let lyrics = input
        .lyrics
        .as_deref()
        .map(|s| s.replace("\r\n", "\n"))
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(ref l) = lyrics {
        if l.chars().count() > 5000 {
            return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "歌词长度不能超过 5000 字符。"));
        }
        if input.instrumental {
            return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "纯音乐模式（instrumental）不能同时传入歌词。"));
        }
    }

    let vocal_gender = match input.vocal_gender.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        None => None,
        Some(v) => {
            if input.instrumental {
                return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "纯音乐模式不能指定人声性别（vocalGender）。"));
            }
            match v.to_ascii_lowercase().as_str() {
                "male" | "m" => Some("m"),
                "female" | "f" => Some("f"),
                _ => return Err(hs_error(HappyShrimpErrorKind::InvalidArgument, "人声性别仅支持 male 或 female。")),
            }
        }
    };

    let mut map = Map::new();
    map.insert("prompt".into(), json!(prompt));
    map.insert("instrumental".into(), json!(input.instrumental));
    map.insert("batchSize".into(), json!(batch_size));
    map.insert("extParams".into(), json!({ "versionId": version_id }));
    if let Some(l) = lyrics { map.insert("lyrics".into(), json!(l)); }
    if input.instrumental || map.contains_key("lyrics") {
        if let Some(t) = input.title.as_deref().map(str::trim).filter(|s| !s.is_empty()) { map.insert("title".into(), json!(t)); }
        if let Some(s) = input.style.as_deref().map(str::trim).filter(|s| !s.is_empty()) { map.insert("style".into(), json!(s)); }
    }
    if let Some(n) = input.negative_tags.as_deref().map(str::trim).filter(|s| !s.is_empty()) { map.insert("negativeTags".into(), json!(n)); }
    if let Some(g) = vocal_gender { map.insert("vocalGender".into(), json!(g)); }
    if let Some(w) = input.style_weight.filter(|v| v.is_finite()) { map.insert("styleWeight".into(), json!(w)); }
    if let Some(w) = input.weirdness.filter(|v| v.is_finite()) { map.insert("weirdness".into(), json!(w)); }
    Ok((model, batch_size, Value::Object(map)))
}

async fn resolve_model_version_id(client: &HappyShrimpClient, requested: &str) -> AppResult<String> {
    let target = normalize_model_version(requested).unwrap_or_else(|| HAPPYSHRIMP_DEFAULT_MODEL.into());
    let models = list_models(client, true).await?;
    let matched: Vec<_> = models.into_iter().filter(|m| m.id == target).collect();
    if matched.len() != 1 {
        let hint = if matched.is_empty() {
            format!("所选模型 {target} 在当前站点暂不可用，请刷新模型列表后重选。")
        } else {
            format!("所选模型 {target} 在当前站点存在多个匹配版本，无法安全提交。")
        };
        return Err(hs_error(HappyShrimpErrorKind::CapabilityNotAvailable, hint));
    }
    Ok(matched[0].version_id.clone())
}

/// 免费报价接口（不扣积分）：校验会员 -> 解析模型 versionId -> 调 `generation/price` -> 附带当前积分余额对比。
pub async fn quote_generation(
    client: &HappyShrimpClient,
    input: &HappyShrimpMusicInput,
) -> AppResult<HappyShrimpQuote> {
    let limits = fetch_membership_limits(client).await?;
    require_member(&limits, &client.site.web_origin)?;
    let requested_model = input
        .model
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(HAPPYSHRIMP_DEFAULT_MODEL);
    let version_id = resolve_model_version_id(client, requested_model).await?;
    let (model, batch_size, payload) = build_generation_payload(input, &version_id)?;

    let reply = client.call_authed("generation/price", Some(&payload), false).await?;
    let price = reply
        .data
        .get("price")
        .and_then(Value::as_f64)
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or_else(|| hs_error(HappyShrimpErrorKind::NetworkOrService, "报价响应缺少有效 price。"))?;
    let quoted_batch = reply
        .data
        .get("batchSize")
        .and_then(Value::as_u64)
        .map(|v| v as u32)
        .unwrap_or(batch_size);
    if quoted_batch != batch_size {
        return Err(hs_error(HappyShrimpErrorKind::NetworkOrService, "报价返回的首数与请求不一致，已停止提交。"));
    }
    if let Some(quoted_mv) = reply
        .data
        .get("modelVersion")
        .and_then(Value::as_str)
        .and_then(normalize_model_version)
    {
        if quoted_mv != model {
            return Err(hs_error(
                HappyShrimpErrorKind::CapabilityNotAvailable,
                format!("报价返回模型（{quoted_mv}）与所选模型（{model}）不一致，未提交任何任务。"),
            ));
        }
    }

    let balance = fetch_credits_balance(client).await.ok();
    let sufficient = balance.map(|b| b >= price).unwrap_or(price == 0.0);
    Ok(HappyShrimpQuote {
        region: client.region(),
        model,
        version_id,
        batch_size,
        price,
        original_price: reply.data.get("originalPrice").and_then(Value::as_f64),
        unit_price: reply.data.get("unitPrice").and_then(Value::as_f64),
        generation_mode: reply.data.get("generationMode").and_then(Value::as_str).map(String::from),
        balance,
        sufficient_credits: sufficient,
    })
}

/// 经用户确认后提交音乐生成任务（带客户端 `max_credits` 上限保护与余额预检，严禁静默重试）。
pub async fn submit_generation(
    client: &HappyShrimpClient,
    input: &HappyShrimpMusicInput,
    max_credits: f64,
) -> AppResult<HappyShrimpGeneration> {
    submit_confirmed(client, input, max_credits, None).await
}

/// 桌面端将报价时的账号和具体模型版本带到建单前再核验。
pub async fn submit_confirmed(client: &HappyShrimpClient, input: &HappyShrimpMusicInput,
    max_credits: f64, confirmation: Option<(&str, &str)>) -> AppResult<HappyShrimpGeneration> {
    if !max_credits.is_finite() || max_credits < 0.0 {
        return Err(hs_error(
            HappyShrimpErrorKind::ConfirmationRequired,
            "必须先获取报价并传入有效的客户端积分上限（maxCredits）后才能生成。",
        ));
    }
    let quote = quote_generation(client, input).await?;
    if confirmation.is_some_and(|(_, version)| version != quote.version_id) {
        return Err(hs_error(HappyShrimpErrorKind::ConfirmationRequired, "模型版本已变化，请重新报价。"));
    }
    if quote.price > max_credits {
        return Err(hs_error(
            HappyShrimpErrorKind::ConfirmationRequired,
            format!(
                "最新报价为 {} 积分，超出你确认的上限 {} 积分。已中止提交，请重新确认报价。",
                quote.price, max_credits
            ),
        ));
    }
    if quote.price > 0.0 {
        if quote.balance.is_none() {
            return Err(hs_error(HappyShrimpErrorKind::ConfirmationRequired, "无法确认积分余额，未提交。请重新报价。"));
        }
        if let Some(balance) = quote.balance {
            if balance < quote.price {
                return Err(hs_error(
                    HappyShrimpErrorKind::InsufficientCredits,
                    format!(
                        "积分余额不足：当前剩余 {} 积分，本次需要 {} 积分。请前往 {} 补充积分。",
                        balance, quote.price, client.site.web_origin
                    ),
                ));
            }
        }
    }

    let (_model, batch_size, payload) = build_generation_payload(input, &quote.version_id)?;
    let reply = match client.create_confirmed(&payload, confirmation.map(|(id,_)| id)).await {
        Ok(r) => r,
        Err(err) => {
            if err.message.contains("[SERVICE_ERROR]") {
                return Err(hs_error(
                    HappyShrimpErrorKind::SubmitOutcomeUnknown,
                    format!(
                        "生成请求提交结果未知（严禁自动重提），请先在「最近任务」核查是否已扣费建单。原始详情：{}",
                        err.message
                    ),
                ));
            }
            return Err(err);
        }
    };

    let Some(generation_id) = reply.data.get("generationId").and_then(json_id_to_string) else {
        return Err(hs_error(
            HappyShrimpErrorKind::SubmitOutcomeUnknown,
            "提交响应缺少 generationId，结果未知（严禁自动重复提交），请先查看最近任务。",
        ));
    };
    let song_ids = reply
        .data
        .get("songIds")
        .and_then(Value::as_array)
        .map(|arr| arr.iter().filter_map(json_id_to_string).collect())
        .unwrap_or_default();
    Ok(HappyShrimpGeneration {
        generation_id,
        status: reply.data.get("status").and_then(Value::as_str).unwrap_or("PENDING").to_string(),
        batch_size: reply.data.get("batchSize").and_then(Value::as_u64).map(|v| v as u32).unwrap_or(batch_size),
        title: input.title.clone(),
        gmt_created: None,
        all_settled: Some(false),
        error_code: None,
        trace_id: reply.trace_id,
        song_ids,
        songs: Vec::new(),
    })
}
