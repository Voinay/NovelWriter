//! 调节制片流程的阶段预算。按当前候选和思考开关计算阶段建议，不写回模型中心。
use super::{EndpointSpec, JsonPolicy};

fn flash_v41(model: &str) -> bool {
    let model = model.to_ascii_lowercase();
    model == "deepseek-v4.1-flash" || model.starts_with("deepseek-v4.1-flash-")
}

/// 已验证过的 Responses 模型族。保留自定义通道和其他模型的原有配置。
pub(super) fn supports_high(spec: &EndpointSpec) -> bool {
    spec.protocol == "openai_responses"
        && spec.extra_body.is_empty()
        && (flash_v41(&spec.model) || spec.model.eq_ignore_ascii_case("qwen4-max"))
}

/// max_tokens_override 仍在协议层最后生效。续跑的低档选择、自定义请求体及其他协议保留原行为。
pub(super) fn stage_limit(
    policy: &JsonPolicy,
    step: &str,
    spec: &mut EndpointSpec,
    default: Option<u32>,
) -> Option<u32> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    let numbered = |prefix| step.strip_prefix(prefix).is_some_and(digits);
    if !supports_high(spec) {
        return default;
    }
    // Flash 的推理与正文共用输出额度。只在实际开启思考的制片工序放宽。
    let flash = flash_v41(&spec.model) && (matches!(spec.thinking.as_str(), "on" | "auto") || crate::security::thinking::explicit(&spec.thinking));
    let batch = step
        .strip_prefix("drama_ep")
        .and_then(|tail| tail.split_once("_shots_b"))
        .is_some_and(|(ep, index)| digits(ep) && digits(index));
    let limit = match policy {
        JsonPolicy::Checked(_) if flash && (numbered("archivist_ch") || batch) => 65_536,
        JsonPolicy::Checked(_)
            if flash && (numbered("drama_screenplay_ep") || numbered("drama_action_timing_ep")) =>
        {
            131_072
        }
        JsonPolicy::Director(_, false) if flash => 131_072,
        JsonPolicy::Standard if flash && numbered("drama_critic_ep") => 131_072,
        JsonPolicy::Checked(_) if numbered("archivist_ch") => 32_768,
        JsonPolicy::Checked(_) if numbered("drama_screenplay_ep") => 32_768,
        JsonPolicy::Director(_, false) => 65_536,
        _ => return default,
    };
    match spec.thinking.as_str() {
        level if crate::security::thinking::explicit(level) => default.map(|n| n.max(limit)),
        "off" => default.map(|n| n.max(16_384)),
        "on" | "auto" => {
            spec.thinking = "production_high".into();
            default.map(|n| n.max(limit))
        }
        _ => default,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::novel::llm_protocols::resolve_effective_max_tokens;
    fn endpoint() -> EndpointSpec {
        EndpointSpec {
            provider: "openai".into(),
            protocol: "openai_responses".into(),
            model: "deepseek-v4.1-flash-1214".into(),
            display_label: String::new(),
            base_url: String::new(),
            api_key: String::new(),
            thinking: "on".into(),
            temperature: 0.5,
            max_tokens_override: None,
            timeout_sec: 60,
            extra_body: Default::default(),
        }
    }
    #[test]
    fn auto_is_scoped_to_supported_responses_routes() {
        let mut spec = endpoint();
        spec.thinking = "auto".into();
        assert!(!super::super::director_budget::prefer_output(&mut spec));
        let director = JsonPolicy::Director(|_| Ok(()), false);
        assert_eq!(
            stage_limit(&director, "drama_ep01", &mut spec, Some(16384)),
            Some(131072)
        );
        assert_eq!(spec.thinking, "production_high");
        spec.thinking = "on".into();
        spec.extra_body
            .insert("custom".into(), serde_json::json!(true));
        assert_eq!(
            stage_limit(&director, "drama_ep01", &mut spec, Some(16384)),
            Some(16384)
        );
        spec.extra_body.clear();
        spec.protocol = "openai_chat".into();
        assert_eq!(
            stage_limit(&director, "drama_ep01", &mut spec, Some(16384)),
            Some(16384)
        );
        assert_eq!(spec.thinking, "on");
    }

    #[test]
    fn phase_limits_do_not_mutate_other_candidates_or_explicit_budgets() {
        let checked = JsonPolicy::Checked(|_| Ok(()));
        let director = JsonPolicy::Director(|_| Ok(()), false);
        for (policy, step, cap) in [
            (&checked, "archivist_ch010", 65536),
            (&checked, "drama_screenplay_ep11", 131072),
            (&checked, "drama_action_timing_ep11", 131072),
            (&director, "drama_ep11", 131072),
            (&checked, "drama_ep101_shots_b12", 65536),
            (&JsonPolicy::Standard, "drama_critic_ep101", 131072),
        ] {
            let mut spec = endpoint();
            let proposed = stage_limit(policy, step, &mut spec, Some(4800));
            assert_eq!(proposed, Some(cap));
            assert_eq!(spec.thinking, "production_high");
            spec.max_tokens_override = Some(13000);
            assert_eq!(
                resolve_effective_max_tokens(&spec, proposed),
                (Some(13000), "model_override")
            );
        }
        let mut spec = endpoint();
        for step in [
            "drama_ep01_shots_b",
            "drama_ep_shots_b3",
            "drama_ep01_shots_b3_review",
            "drama_critic_ep01",
            "write_ch001",
            "archivist_ch",
            "archivist_ch001_summary",
            "drama_ep01",
        ] {
            assert_eq!(
                stage_limit(&checked, step, &mut spec, Some(4800)),
                Some(4800)
            );
            assert_eq!(spec.thinking, "on");
        }
        spec.thinking = "off".into();
        assert_eq!(
            stage_limit(&checked, "archivist_ch001", &mut spec, Some(4800)),
            Some(16384)
        );
        assert_eq!(spec.thinking, "off");
        spec.model = "gpt-6.2-sol".into();
        assert_eq!(
            stage_limit(&director, "drama_ep01", &mut spec, Some(16384)),
            Some(16384)
        );
        spec.model = "qwen4-max".into();
        spec.thinking = "auto".into();
        assert_eq!(
            stage_limit(&director, "drama_ep01", &mut spec, Some(16384)),
            Some(65536)
        );
        for (policy, step, expected) in [
            (&checked, "archivist_ch002", 32768),
            (&checked, "drama_screenplay_ep03", 32768),
            (&checked, "drama_ep01_shots_b1", 9000),
            (&JsonPolicy::Standard, "drama_critic_ep01", 9000),
        ] {
            spec.thinking = "auto".into();
            assert_eq!(
                stage_limit(policy, step, &mut spec, Some(9000)),
                Some(expected)
            );
        }
        spec.thinking = "director_low".into();
        assert_eq!(
            stage_limit(&director, "drama_ep01", &mut spec, Some(16384)),
            Some(16384)
        );
    }

    #[test]
    fn fixed_effort_keeps_stage_headroom_without_promotion() {
        for level in ["low", "high", "max"] {
            let mut spec = endpoint();
            spec.thinking = level.into();
            assert!(!super::super::director_budget::prefer_output(&mut spec));
            let n = stage_limit(&JsonPolicy::Standard, "drama_critic_ep01", &mut spec, Some(9000));
            assert_eq!(n, Some(131072));
            assert_eq!(spec.thinking, level);
        }
    }
}
