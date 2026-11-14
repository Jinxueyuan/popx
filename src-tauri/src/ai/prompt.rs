//! 内置 AI 动作 prompt 模板。

use crate::config::AiActionConfig;

/// AI 动作类型（M6b 的弹条/设置页引用）。
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiKind {
    Translate,
    Polish,
    Explain,
    Summarize,
}

#[allow(dead_code)]
impl AiKind {
    pub fn key(&self) -> &'static str {
        match self {
            AiKind::Translate => "translate",
            AiKind::Polish => "polish",
            AiKind::Explain => "explain",
            AiKind::Summarize => "summarize",
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            AiKind::Translate => "翻译",
            AiKind::Polish => "润色",
            AiKind::Explain => "解释",
            AiKind::Summarize => "总结",
        }
    }

    pub fn temperature(&self) -> f64 {
        match self {
            AiKind::Translate | AiKind::Polish => 0.3,
            AiKind::Explain | AiKind::Summarize => 0.5,
        }
    }
}

/// 语言代码 → 中文名；未知代码原样保留。
fn lang_name(code: &str) -> String {
    match code {
        "zh" => "中文",
        "en" => "英文",
        "ja" => "日语",
        "ko" => "韩语",
        "fr" => "法语",
        "de" => "德语",
        other => other,
    }
    .to_string()
}

fn default_system(kind: AiKind, cfg: &AiActionConfig) -> String {
    match kind {
        AiKind::Translate => {
            let lang = cfg.target_lang.trim();
            if lang.is_empty() || lang == "auto" {
                "你是翻译引擎。检测输入语言：中文翻成英文，其他语言翻成中文。只输出译文本身，不要任何解释、注释或引号。".to_string()
            } else {
                format!(
                    "你是翻译引擎。将用户文本翻译成{}，只输出译文本身，不要任何解释、注释或引号。",
                    lang_name(lang)
                )
            }
        }
        AiKind::Polish => "你是文本润色助手。改写用户文本：保持原意不变，改进表达的流畅度与用词。只输出润色后的文本，不要任何解释。".to_string(),
        AiKind::Explain => "你是解释助手。简洁地解释用户文本的含义、概念或用法，使用与原文相同的语言回答，控制在三句话以内。".to_string(),
        AiKind::Summarize => "你是总结助手。用一两句话总结用户文本的核心内容，使用与原文相同的语言。".to_string(),
    }
}

/// 生成 (system, user) 两段消息。prompt_override 非空时完全替代 system。
pub fn build_messages(kind: AiKind, cfg: &AiActionConfig, text: &str) -> (String, String) {
    let system = if cfg.prompt_override.trim().is_empty() {
        default_system(kind, cfg)
    } else {
        cfg.prompt_override.clone()
    };
    (system, text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translate_default_system() {
        let cfg = AiActionConfig {
            target_lang: "en".into(),
            ..Default::default()
        };
        let (system, user) = build_messages(AiKind::Translate, &cfg, "你好");
        assert!(system.contains("只输出译文"), "system: {system}");
        assert!(system.contains("英文"), "system: {system}");
        assert_eq!(user, "你好");
    }

    #[test]
    fn translate_target_zh() {
        let cfg = AiActionConfig {
            target_lang: "zh".into(),
            ..Default::default()
        };
        let (system, _) = build_messages(AiKind::Translate, &cfg, "hello");
        assert!(system.contains("中文"), "system: {system}");
    }

    #[test]
    fn override_replaces_system() {
        let cfg = AiActionConfig {
            prompt_override: "自定义系统提示".into(),
            target_lang: "zh".into(),
            ..Default::default()
        };
        let (system, user) = build_messages(AiKind::Translate, &cfg, "原文");
        assert_eq!(system, "自定义系统提示");
        assert_eq!(user, "原文");
    }

    #[test]
    fn other_kinds_system_nonempty_and_user_raw() {
        for kind in [AiKind::Polish, AiKind::Explain, AiKind::Summarize] {
            let cfg = AiActionConfig::default();
            let (system, user) = build_messages(kind, &cfg, "  keep  spaces \n");
            assert!(!system.is_empty());
            assert_eq!(user, "  keep  spaces \n");
        }
    }
}
