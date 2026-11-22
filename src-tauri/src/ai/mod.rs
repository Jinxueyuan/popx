//! AI 后端：prompt 模板、OpenAI 兼容客户端、API key 凭据库。

pub mod api;
pub mod prompt;

use crate::config::{AiActions, AiActionConfig, Config};
use prompt::AiKind;

/// 凭据管理器里的键名
fn cred_key(provider_id: &str) -> String {
    format!("popx/provider/{provider_id}")
}

/// Windows 凭据管理器（generic credential），blob 存 UTF-8 字节。
mod cred {
    use std::ffi::c_void;
    use windows::core::PCWSTR;
    use windows::Win32::Security::Credentials::{
        CRED_TYPE_GENERIC, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CredDeleteW, CredFree,
        CredReadW, CredWriteW,
    };

    fn to_wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn save(target: &str, secret: &str) -> Result<(), String> {
        let mut target_w = to_wide(target);
        let mut user_w = to_wide("popx");
        let mut blob = secret.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: windows::core::PWSTR(target_w.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: windows::core::PWSTR(user_w.as_mut_ptr()),
            ..Default::default()
        };
        unsafe { CredWriteW(&cred, 0) }.map_err(|e| e.to_string())
    }

    pub fn read(target: &str) -> Option<String> {
        let target_w = to_wide(target);
        let mut cred: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            CredReadW(
                PCWSTR(target_w.as_ptr()),
                CRED_TYPE_GENERIC,
                None,
                &mut cred,
            )
            .ok()?;
            if cred.is_null() {
                return None;
            }
            let c = &*cred;
            let bytes = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            };
            CredFree(cred as *const c_void);
            Some(String::from_utf8_lossy(&bytes).into_owned())
        }
    }

    pub fn delete(target: &str) -> bool {
        let target_w = to_wide(target);
        unsafe { CredDeleteW(PCWSTR(target_w.as_ptr()), CRED_TYPE_GENERIC, None).is_ok() }
    }
}

/// 写 API key；key 只写不读回前端。
pub fn save_api_key(provider_id: &str, key: &str) -> Result<(), String> {
    cred::save(&cred_key(provider_id), key)
}

pub fn read_api_key(provider_id: &str) -> Option<String> {
    cred::read(&cred_key(provider_id))
}

pub fn delete_api_key(provider_id: &str) -> bool {
    cred::delete(&cred_key(provider_id))
}

fn action_cfg(actions: &AiActions, kind: AiKind) -> &AiActionConfig {
    match kind {
        AiKind::Translate => &actions.translate,
        AiKind::Polish => &actions.polish,
        AiKind::Explain => &actions.explain,
        AiKind::Summarize => &actions.summarize,
    }
}

/// 取某 AI 动作的 (base_url, api_key, model)——从 config + 凭据库。
pub fn resolve(cfg: &Config, kind: AiKind) -> Result<(String, String, String), String> {
    let action = action_cfg(&cfg.ai.actions, kind);
    if !action.enabled
        || action.provider_id.trim().is_empty()
        || action.model.trim().is_empty()
    {
        return Err(format!("AI {} 未配置 provider 或模型", kind.label()));
    }
    let provider = cfg
        .ai
        .providers
        .iter()
        .find(|p| p.id == action.provider_id)
        .ok_or_else(|| {
            format!(
                "AI {} 的 provider 不存在：{}",
                kind.label(),
                action.provider_id
            )
        })?;
    // 未存 key 时返回空串（本地 Ollama 无需鉴权）
    let key = read_api_key(&provider.id).unwrap_or_default();
    Ok((provider.base_url.clone(), key, action.model.clone()))
}

/// 执行一次 AI 动作（M6b 的 command 会包一层）。
#[allow(dead_code)]
pub async fn run(kind: AiKind, cfg: Config, text: &str) -> Result<String, String> {
    let action = action_cfg(&cfg.ai.actions, kind).clone();
    let (base, key, model) = resolve(&cfg, kind)?;
    let (system, user) = prompt::build_messages(kind, &action, text);
    api::chat(&base, &key, &model, &system, &user, kind.temperature()).await
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 测试结束（含 panic）时清理凭据
    struct Cleanup(&'static str);

    impl Drop for Cleanup {
        fn drop(&mut self) {
            delete_api_key(self.0);
        }
    }

    #[test]
    fn cred_roundtrip() {
        let id = "popx-test-x";
        let _guard = Cleanup(id);
        delete_api_key(id);

        save_api_key(id, "secret123").unwrap();
        assert_eq!(read_api_key(id), Some("secret123".to_string()));
        assert!(delete_api_key(id));
        assert_eq!(read_api_key(id), None);
    }

    #[test]
    fn cred_read_missing_none() {
        let id = "popx-test-nonexistent";
        let _guard = Cleanup(id);
        delete_api_key(id);
        assert_eq!(read_api_key(id), None);
    }

    #[test]
    fn cred_overwrite() {
        let id = "popx-test-overwrite";
        let _guard = Cleanup(id);
        delete_api_key(id);

        save_api_key(id, "first").unwrap();
        save_api_key(id, "second").unwrap();
        assert_eq!(read_api_key(id), Some("second".to_string()));
    }
}
