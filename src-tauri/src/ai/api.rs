//! OpenAI 兼容 Chat Completions 客户端（非流式）。

use serde::{Deserialize, Serialize};

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f64,
    max_tokens: u32,
    stream: bool,
}

#[derive(Deserialize)]
struct ChatResp {
    choices: Vec<Choice>,
}

#[derive(Deserialize)]
struct Choice {
    message: RespMessage,
}

#[derive(Deserialize)]
struct RespMessage {
    content: String,
}

fn parse_chat_response(body: &str) -> Result<String, String> {
    let resp: ChatResp = serde_json::from_str(body)
        .map_err(|_| "响应格式不兼容（非 OpenAI 格式）".to_string())?;
    let content = resp
        .choices
        .first()
        .ok_or_else(|| "响应格式不兼容（非 OpenAI 格式）".to_string())?
        .message
        .content
        .clone();
    if content.trim().is_empty() {
        return Err("模型返回空内容".to_string());
    }
    Ok(content)
}

/// OpenAI 兼容 chat completion（非流式）。30s 超时。
/// base_url 末尾去掉 '/'，POST {base}/chat/completions
pub async fn chat(
    base_url: &str,
    api_key: &str,
    model: &str,
    system: &str,
    user: &str,
    temperature: f64,
) -> Result<String, String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(30))
        .build()
        .map_err(|e| e.to_string())?;

    let url = format!(
        "{}/chat/completions",
        base_url.trim_end_matches('/')
    );
    let body = ChatBody {
        model,
        messages: vec![
            ChatMessage {
                role: "system",
                content: system,
            },
            ChatMessage {
                role: "user",
                content: user,
            },
        ],
        temperature,
        max_tokens: 2048,
        stream: false,
    };

    let mut req = client.post(&url).json(&body);
    if !api_key.is_empty() {
        req = req.header("Authorization", format!("Bearer {api_key}"));
    }

    let resp = req.send().await.map_err(|e| {
        if e.is_timeout() {
            "请求超时（30s）".to_string()
        } else {
            e.to_string()
        }
    })?;

    let status = resp.status();
    if !status.is_success() {
        return Err(match status.as_u16() {
            401 | 403 => "API key 无效或无权限".to_string(),
            429 => "请求过于频繁（限流）".to_string(),
            s if s >= 500 => format!("服务端错误 {s}"),
            s => format!("请求失败 {s}"),
        });
    }

    let text = resp.text().await.map_err(|e| e.to_string())?;
    parse_chat_response(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_chat_response_ok() {
        let body = r#"{"choices":[{"message":{"content":"你好"}}]}"#;
        assert_eq!(parse_chat_response(body).unwrap(), "你好");
    }

    #[test]
    fn parse_multi_choice_index0() {
        let body = r#"{"choices":[{"message":{"content":"first"}},{"message":{"content":"second"}}]}"#;
        assert_eq!(parse_chat_response(body).unwrap(), "first");
    }

    #[test]
    fn parse_missing_choices_err() {
        assert!(parse_chat_response(r#"{"id":"x"}"#).is_err());
    }
}
