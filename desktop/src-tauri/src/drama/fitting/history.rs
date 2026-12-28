//! 候选版本与锁图分开。仅显式确认发布标准图，保留旧版本；兼容 RenderLab 既有历史。
use super::*;
use std::io::Write;

pub(super) fn published(d: &Path, key: &str) -> AppResult<Vec<PathBuf>> {
    let dir = d.join("reference_images");
    if !dir.exists() {
        return Ok(vec![]);
    }
    trusted(&dir)?;
    Ok(["png", "jpg", "jpeg", "webp"]
        .iter()
        .map(|e| dir.join(format!("{key}.{e}")))
        .filter(|p| p.is_file())
        .collect())
}
pub(super) fn url(f: &Path) -> AppResult<String> {
    let b = bytes(f)?;
    let mime = match image::guess_format(&b) {
        Ok(image::ImageFormat::Png) => "png",
        Ok(image::ImageFormat::Jpeg) => "jpeg",
        Ok(image::ImageFormat::WebP) => "webp",
        _ => return Err(AppError::invalid("图片类型不支持")),
    };
    Ok(format!("data:image/{mime};base64,{}", STANDARD.encode(b)))
}
fn write_new(p: &Path, b: &[u8]) -> AppResult<()> {
    let mut f = fs::File::create_new(p).map_err(io)?;
    f.write_all(b).and_then(|_| f.sync_all()).map_err(io)
}
impl Room {
    fn check_history(&self, create: bool) -> AppResult<bool> {
        let parent = self.history.parent().unwrap();
        for p in [parent, self.history.as_path()] {
            if !p.exists() {
                if !create {
                    return Ok(false);
                }
                if let Err(e) = fs::create_dir(p) {
                    if e.kind() != std::io::ErrorKind::AlreadyExists {
                        return Err(io(e));
                    }
                }
            }
            trusted(p)?;
        }
        Ok(true)
    }
    fn versions(&self) -> AppResult<Vec<(String, PathBuf, String)>> {
        let mut v = vec![];
        if self.check_history(false)? {
            for entry in fs::read_dir(&self.history).map_err(io)?.flatten() {
                let p = entry.path();
                if p.extension()
                    .and_then(|s| s.to_str())
                    .is_some_and(|s| matches!(s, "png" | "jpg" | "jpeg" | "webp"))
                    && entry.file_type().is_ok_and(|t| t.is_file())
                {
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    let tag = object(&p.with_extension("json"))
                        .ok()
                        .and_then(|s| s["source"].as_str().map(String::from))
                        .unwrap_or_else(|| "历史锁图".to_string());
                    v.push((name, p, tag));
                }
            }
        }
        if let Some(d) = &self.drama {
            let renders = d.join("renders");
            let dir = renders.join("images");
            if dir.is_dir() {
                trusted(&renders)?;
                trusted(&dir)?;
                if let Ok(state) = object(&renders.join("render_state.json")) {
                    for item in state["image_history"][&self.card().key]
                        .as_array()
                        .into_iter()
                        .flatten()
                    {
                        let Some(rel) = item["rel_path"].as_str() else {
                            continue;
                        };
                        let Some(name) = rel.strip_prefix("renders/images/") else {
                            continue;
                        };
                        if name.contains(['/', '\\', ':']) || name.starts_with('.') {
                            continue;
                        }
                        let p = dir.join(name);
                        if fs::symlink_metadata(&p).is_ok_and(|m| m.is_file()) {
                            v.push((format!("full-{}", digest(rel)), p, "RenderLab".into()));
                        }
                    }
                }
            }
        }
        v.sort_by_cached_key(|(_, p, _)| {
            std::cmp::Reverse(fs::metadata(p).and_then(|m| m.modified()).ok())
        });
        Ok(v)
    }
    pub(super) fn image(&self, key: &str) -> AppResult<Vec<u8>> {
        if let Some((_, f)) = self.sources.iter().find(|(k, _)| k == key) {
            return bytes(f);
        }
        for (k, p, _) in self.versions()? {
            if key.starts_with(&format!("{k}:")) {
                let b = bytes(&p)?;
                if key == format!("{k}:{}", digest(&b)) {
                    return Ok(b);
                }
            }
        }
        Err(AppError::invalid("候选已变更，请刷新"))
    }
    pub(super) fn candidates(&self) -> AppResult<Vec<Value>> {
        let mut list = vec![];
        for (key, f, label) in self.versions()? {
            if let Ok(b) = bytes(&f) {
                list.push(json!({"id":format!("{key}:{}",digest(&b)),"label":label}));
            }
        }
        Ok(list)
    }
    pub(super) fn store(&self, b: &[u8], source: &str, prompt: &str) -> AppResult<Value> {
        let png = render_core::png(b).map_err(AppError::invalid)?;
        self.check_history(true)?;
        let hash = digest(&png);
        let f = self.history.join(format!("{hash}.png"));
        if f.is_symlink() {
            return Err(AppError::invalid("候选文件路径异常"));
        }
        if !f.exists() {
            let tmp = self.history.join(format!("{}.tmp", id()));
            write_new(&tmp, &png)?;
            fs::rename(tmp, &f).map_err(io)?;
            crate::novel::storage::atomic_write_json(
                &f.with_extension("json"),
                &json!({"source":source,"prompt":prompt,"base":self.version}),
            )?;
        }
        Ok(json!(format!("{hash}.png:{hash}")))
    }
    fn archive(&self, path: &Path) -> AppResult<()> {
        let b = bytes(path)?;
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if !matches!(ext.as_str(), "png" | "jpeg" | "jpg" | "webp") {
            return Err(AppError::invalid("历史图格式异常"));
        }
        self.check_history(true)?;
        let dest = self.history.join(format!("{}.{ext}", digest(&b)));
        if dest.exists() {
            return if bytes(&dest)? == b {
                Ok(())
            } else {
                Err(AppError::invalid("历史图已损坏"))
            };
        }
        let tmp = self.history.join(format!("{}.tmp", id()));
        write_new(&tmp, &b)?;
        fs::rename(tmp, dest).map_err(io)
    }
    pub(super) fn publish(&self, work: &Path, a: &Action) -> AppResult<Value> {
        let c = self.card();
        let png = render_core::png(&self.image(&a.candidate)?).map_err(AppError::invalid)?;
        if let Some(d) = &self.drama {
            let dir = folder(d, "reference_images")?;
            let mutex = folder(d, ".fitting_locks")?.join(&c.key);
            if mutex.is_symlink() {
                return Err(AppError::invalid("非法锁文件"));
            }
            let lease = fs::OpenOptions::new()
                .create(true)
                .truncate(false)
                .read(true)
                .write(true)
                .open(mutex)
                .map_err(io)?;
            lease
                .try_lock()
                .map_err(|_| AppError::invalid("另一个工作台正在定妆"))?;
            Room::open(work, a)?;
            let old = published(d, &c.key)?;
            for p in &old {
                self.archive(p)?;
            }
            let tmp = dir.join(format!("{}.tmp", id()));
            write_new(&tmp, &png)?;
            let dest = dir.join(format!("{}.png", c.key));
            fs::rename(tmp, &dest).map_err(io)?;
            for p in old {
                if p != dest {
                    fs::remove_file(p).map_err(io)?;
                }
            }
        } else {
            if let Some(old) = &c.pin {
                self.archive(old)?;
            }
            ip_vault::upload_ip_media(
                work,
                &a.ip_id,
                &c.kind,
                &c.target,
                "ref.png",
                &STANDARD.encode(&png),
            )?;
        }
        Ok(json!(true))
    }
    pub(super) fn export(&self, a: &Action) -> AppResult<Value> {
        let ip = self
            .actors
            .iter()
            .find(|ip| ip.id == a.ip_id)
            .ok_or_else(|| AppError::invalid("请选择 IP 演员"))?;
        let m = ip
            .members
            .iter()
            .find(|m| m.id == self.card().target && self.card().kind.starts_with("member"))
            .ok_or_else(|| AppError::invalid("请选择演员"))?;
        let dir = folder(&folder(&self.root, ".actor_exports")?, &id())?;
        for (stem, rel) in [
            ("01-portrait", &m.ref_image_rel),
            ("02-alternate", &m.alt_ref_image_rel),
            ("03-voice", &m.voice_audio_rel),
        ] {
            if let Some(r) = rel {
                let f = media_file_path(&self.root, r)
                    .ok_or_else(|| AppError::invalid("演员素材缺失"))?;
                let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
                if !matches!(ext, "jpg" | "jpeg" | "png" | "webp" | "wav" | "m4a" | "mp3") {
                    return Err(AppError::invalid("素材类型无效"));
                }
                write_new(&dir.join(format!("{stem}.{ext}")), &bytes(&f)?)?;
            }
        }
        write_new(
            &dir.join("演员资料.txt"),
            format!(
                "署名　{}\n本色名　{}\n形象　{}\n表演　{}\n声音　{}\n",
                casting::credit(m),
                m.name,
                m.appearance,
                m.performance,
                m.voice_prompt
            )
            .as_bytes(),
        )?;
        Ok(json!(dir))
    }
}
