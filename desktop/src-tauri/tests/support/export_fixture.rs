//! 跨应用联调夹具仅写到指定的新文件，拒绝覆盖上次导出的样本。

use std::fs::{File, OpenOptions};
use std::io;
use std::path::Path;

/// 以独占方式创建文件并流式复制已发布归档。
pub(super) fn publish_test_fixture(src: &Path, dst: &Path) {
    let mut input = File::open(src).unwrap();
    // 环境指定的联调目录可能已有输出；测试只允许创建全新的文件。
    let mut output = OpenOptions::new().write(true).create_new(true).open(dst).unwrap();
    io::copy(&mut input, &mut output).unwrap();
}
