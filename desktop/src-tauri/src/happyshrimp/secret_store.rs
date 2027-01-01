//! HappyShrimp 凭据安全存储抽象（`OsSecretStore` 委托系统安全后端，测试使用 `MemorySecretStore`）。
//!
//! 安全不变量：`RegionCredential` 实现脱敏 `Debug`，令牌永不写入日志、项目文件或暴露给前端。

use base64::Engine;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fmt;
use std::path::PathBuf;
use std::sync::Mutex;

use crate::happyshrimp::secret_platform::{
    backend_label, platform_delete, platform_load, platform_save,
};
use crate::happyshrimp::HappyShrimpRegion;
use crate::response::{AppError, AppResult};

/// 单个站点的令牌凭据（自定义 `Debug` 自动脱敏）。
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegionCredential {
    pub app_id: String,
    pub access_token: String,
    pub refresh_token: String,
    pub access_expires_at_ms: i64,
    pub refresh_expires_at_ms: i64,
    #[serde(default)]
    pub user_id: String,
    #[serde(default)]
    pub nickname: String,
}

impl fmt::Debug for RegionCredential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RegionCredential")
            .field("app_id", &self.app_id)
            .field("access_token", &"<redacted>")
            .field("refresh_token", &"<redacted>")
            .field("access_expires_at_ms", &self.access_expires_at_ms)
            .field("refresh_expires_at_ms", &self.refresh_expires_at_ms)
            .field("user_id", &self.user_id)
            .finish()
    }
}

/// 持久化在系统安全存储中的完整凭据记录。
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCredentials {
    pub version: u32,
    pub device_id: String,
    pub active_region: Option<HappyShrimpRegion>,
    pub regions: HashMap<String, RegionCredential>,
}

impl Default for StoredCredentials {
    fn default() -> Self {
        Self {
            version: 1,
            device_id: uuid::Uuid::new_v4().to_string(),
            active_region: None,
            regions: HashMap::new(),
        }
    }
}

/// 凭据安全存储抽象（生产用 `OsSecretStore`，测试用 `MemorySecretStore`）。
pub trait SecretStore: Send + Sync {
    fn backend_label(&self) -> &'static str;
    fn load(&self) -> AppResult<StoredCredentials>;
    fn save(&self, creds: &StoredCredentials) -> AppResult<()>;
    fn delete_all(&self) -> AppResult<()>;

    fn read_region(&self, region: HappyShrimpRegion) -> AppResult<Option<RegionCredential>> {
        let store = self.load()?;
        Ok(store.regions.get(region.as_str()).cloned())
    }

    fn device_id(&self) -> AppResult<String> {
        let mut store = self.load()?;
        if store.device_id.trim().is_empty() {
            store.device_id = uuid::Uuid::new_v4().to_string();
            self.save(&store)?;
        }
        Ok(store.device_id)
    }

    fn write_region(&self, region: HappyShrimpRegion, cred: RegionCredential) -> AppResult<()> {
        let mut store = self.load()?;
        if store.device_id.trim().is_empty() {
            store.device_id = uuid::Uuid::new_v4().to_string();
        }
        store.active_region = Some(region);
        store.regions.insert(region.as_str().to_string(), cred);
        self.save(&store)
    }

    fn clear_region(&self, region: HappyShrimpRegion) -> AppResult<()> {
        let mut store = self.load()?;
        store.regions.remove(region.as_str());
        if store.active_region == Some(region) {
            store.active_region = store.regions.keys().next().map(|k| {
                if k == "global" {
                    HappyShrimpRegion::Global
                } else {
                    HappyShrimpRegion::Cn
                }
            });
        }
        if store.regions.is_empty() {
            let _ = self.delete_all();
            return Ok(());
        }
        self.save(&store)
    }
}

/// 操作系统原生安全存储（macOS Keychain / Windows DPAPI / Linux Secret Service）。
pub struct OsSecretStore {
    app_data_dir: PathBuf,
    lock: Mutex<()>,
}

impl OsSecretStore {
    pub fn new(app_data_dir: PathBuf) -> Self {
        Self { app_data_dir, lock: Mutex::new(()) }
    }

    fn encode_payload(creds: &StoredCredentials) -> AppResult<String> {
        let raw = serde_json::to_vec(creds)
            .map_err(|e| AppError::io(format!("序列化 HappyShrimp 凭据失败: {e}")))?;
        Ok(base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(raw))
    }

    fn decode_payload(encoded: &str) -> AppResult<StoredCredentials> {
        let trimmed = encoded.trim();
        if trimmed.is_empty() {
            return Ok(StoredCredentials::default());
        }
        let raw = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .decode(trimmed)
            .map_err(|_| AppError::io("本机安全存储中的 HappyShrimp 凭据已损坏，请重新登录。"))?;
        serde_json::from_slice(&raw)
            .map_err(|_| AppError::io("本机安全存储中的 HappyShrimp 凭据格式无效，请重新登录。"))
    }
}

impl SecretStore for OsSecretStore {
    fn backend_label(&self) -> &'static str {
        backend_label()
    }

    fn load(&self) -> AppResult<StoredCredentials> {
        let _guard = self.lock.lock().map_err(|_| AppError::io("凭据存储锁不可用"))?;
        match platform_load(&self.app_data_dir)? {
            Some(encoded) => Self::decode_payload(&encoded),
            None => Ok(StoredCredentials::default()),
        }
    }

    fn save(&self, creds: &StoredCredentials) -> AppResult<()> {
        let _guard = self.lock.lock().map_err(|_| AppError::io("凭据存储锁不可用"))?;
        let encoded = Self::encode_payload(creds)?;
        platform_save(&self.app_data_dir, &encoded)
    }

    fn delete_all(&self) -> AppResult<()> {
        let _guard = self.lock.lock().map_err(|_| AppError::io("凭据存储锁不可用"))?;
        platform_delete(&self.app_data_dir)
    }
}

/// 纯内存安全存储实现（供单元测试与 Mock 集成测试使用）。
#[cfg(test)]
pub struct MemorySecretStore {
    inner: Mutex<StoredCredentials>,
}

#[cfg(test)]
impl MemorySecretStore {
    pub fn new() -> Self {
        Self { inner: Mutex::new(StoredCredentials::default()) }
    }
}

#[cfg(test)]
impl SecretStore for MemorySecretStore {
    fn backend_label(&self) -> &'static str {
        "Memory (Test)"
    }

    fn load(&self) -> AppResult<StoredCredentials> {
        Ok(self.inner.lock().unwrap().clone())
    }

    fn save(&self, creds: &StoredCredentials) -> AppResult<()> {
        *self.inner.lock().unwrap() = creds.clone();
        Ok(())
    }

    fn delete_all(&self) -> AppResult<()> {
        let dev = self.inner.lock().unwrap().device_id.clone();
        *self.inner.lock().unwrap() = StoredCredentials {
            device_id: dev,
            ..StoredCredentials::default()
        };
        Ok(())
    }
}
