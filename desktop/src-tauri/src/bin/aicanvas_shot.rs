//! 无头归档交换入口。按指定的基线版本编辑 AI Canvas 分镜时长，输出独立项目包。

use std::{env, ffi::OsString, path::Path, process::ExitCode};

use novelwriter_studio_lib::{
    files::archive_v4_roundtrip::{set_shot_duration, ShotDurationReceipt},
    response::{AppError, AppResult},
};
use serde_json::json;

const USAGE: &str =
    "aicanvas_shot <输入.aicanvas> <输出.aicanvas> <基线修订> <画布ID> <分镜表节点ID> <镜头行ID> <秒>";

fn edit(args: &[OsString]) -> AppResult<ShotDurationReceipt> {
    let [input, output, base, canvas, sheet, shot, duration] = args else {
        return Err(AppError::invalid(USAGE));
    };
    let [Some(base), Some(canvas), Some(sheet), Some(shot)] =
        [base.to_str(), canvas.to_str(), sheet.to_str(), shot.to_str()]
    else {
        return Err(AppError::invalid("修订和对象 ID 必须是有效的 UTF-8 字符串"));
    };
    let seconds = duration
        .to_str()
        .and_then(|value| value.parse::<f64>().ok())
        .ok_or_else(|| AppError::invalid("时长必须为数字，单位为秒"))?;
    set_shot_duration(
        Path::new(input),
        Path::new(output),
        base,
        canvas,
        sheet,
        shot,
        seconds,
    )
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [arg] if arg == "--help" || arg == "-h") {
        println!("{USAGE}");
        return ExitCode::SUCCESS;
    }
    match edit(&args) {
        Ok(receipt) => {
            println!("{}", json!({ "ok": true, "data": receipt }));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{}", json!({
                "ok": false, "error": { "code": error.code, "message": error.message },
            }));
            ExitCode::FAILURE
        }
    }
}
