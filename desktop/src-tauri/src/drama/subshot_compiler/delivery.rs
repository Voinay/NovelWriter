//! 批次回包经过排序与字段校验后统一落到任务，离线回放复用同一展开、绑定和方言路径。
use crate::drama::shotlist_postprocess::bind_block_voice_tokens;
use crate::drama::video_prompt_adapter::{
    enforce_video_block_limits, strip_object_speaker_mouths, VideoModelSpec,
};
use crate::drama::video_prompt_dialects::sanitize_dialect_prompt;
use serde_json::{json, Value};

/// 新编译后只缓存本轮生成的方言，避免复用上一版其他模型的旧稿。
pub(in crate::drama) fn apply(
    block: &mut Value,
    row: &Value,
    prompt: &str,
    cast: &Value,
    objects: &[String],
    spec: VideoModelSpec,
) -> bool {
    if let Some(assets) = row["referenced_assets"]
        .as_array()
        .filter(|a| !a.is_empty())
    {
        block["referenced_assets"] = json!(assets);
    }
    if block["director_version"] == crate::drama::screenplay::VERSION_V2 {
        if let Some(props) = row.get("nonvisual_props") {
            block["nonvisual_props"] = props.clone();
        } else if let Some(obj) = block.as_object_mut() {
            obj.remove("nonvisual_props");
        }
    }
    block["prompt"] = json!(crate::drama::screenplay::native::expand(
        block,
        sanitize_dialect_prompt(prompt, spec)
    ));
    super::record_local_cuts(block, row);
    bind_block_voice_tokens(block, cast, spec);
    enforce_video_block_limits(block, spec);
    strip_object_speaker_mouths(block, objects);
    crate::drama::screenplay::reference::complete(block, spec);
    let Some(clean) = block["prompt"].as_str().map(String::from) else {
        return false;
    };
    if block["director_version"].as_str() == Some(crate::drama::screenplay::VERSION_V2) {
        if let Ok(defs) = crate::drama::screenplay::subject_binding::parse_subject_definitions(&clean) {
            let empty = crate::drama::screenplay::subject_binding::AuthorizedRegistry::default();
            block["subject_bindings"] = crate::drama::screenplay::subject_binding::bindings_to_json(&defs, &empty);
        }
    }
    block["prompt_dialect"] = json!(spec.id);
    block["prompt_variants"] = json!({spec.id:clean});
    true
}
