//! Language-model features: catch-up summaries, translation and the assistant.
//! Prompt building and output cleaning are plain functions with unit tests;
//! `complete` calls the model through the AI gateway.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Most characters of conversation sent along with a request.
const MAX_CONTEXT_CHARS: usize = 24_000;
/// Longest answer kept, in characters.
const MAX_OUTPUT_CHARS: usize = 4_000;

/// One line of a conversation, as the app sends it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct ChatLine {
    #[serde(default)]
    pub time: String,
    #[serde(default)]
    pub nick: String,
    pub text: String,
}

/// A prompt ready for the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prompt {
    pub system: String,
    pub user: String,
    pub max_tokens: u32,
}

/// What the model returned, with what it cost.
#[derive(Debug, Clone, PartialEq)]
pub struct Completion {
    pub text: String,
    pub model: String,
    pub input_tokens: u32,
    pub output_tokens: u32,
    pub neurons: f64,
}

/// The newest lines of a conversation that fit in the context budget,
/// formatted as `[12:34] <nick> text`.
pub fn transcript(lines: &[ChatLine]) -> String {
    let mut kept: Vec<String> = Vec::new();
    let mut size = 0;
    for line in lines.iter().rev() {
        let formatted = if line.nick.is_empty() {
            format!("[{}] * {}", line.time, line.text)
        } else {
            format!("[{}] <{}> {}", line.time, line.nick, line.text)
        };
        size += formatted.len() + 1;
        if size > MAX_CONTEXT_CHARS {
            break;
        }
        kept.push(formatted);
    }
    kept.reverse();
    kept.join("\n")
}

fn language_or_default(language: &str) -> &str {
    let language = language.trim();
    if language.is_empty() {
        "English"
    } else {
        language
    }
}

pub fn summary_prompt(
    conversation: &str,
    lines: &[ChatLine],
    nick: &str,
    language: &str,
) -> Prompt {
    let language = language_or_default(language);
    let mut system = format!(
        "You summarize IRC conversations for someone who was away. Write in {language}. \
         Give 3 to 7 short bullet points starting with \"- \": the topics, any decisions or \
         answers, open questions, and links that were shared. Name who said what when it \
         matters. Plain text only, no headings, no bold, no preamble."
    );
    if !nick.is_empty() {
        system.push_str(&format!(
            " The reader's nickname is {nick}; put anything addressed to them first."
        ));
    }
    let user = format!("Conversation in {conversation}:\n\n{}", transcript(lines));
    Prompt {
        system,
        user,
        max_tokens: 500,
    }
}

pub fn translate_prompt(text: &str, target: &str) -> Prompt {
    let target = language_or_default(target);
    Prompt {
        system: format!(
            "Translate the user's chat message into {target}. Keep nicknames, channel names, \
             URLs, code and emoji exactly as they are, and keep the tone. If it is already in \
             {target}, return it unchanged. Reply with the translation only."
        ),
        user: text.to_string(),
        // Room for languages that need more tokens than the source.
        max_tokens: (text.len() as u32 / 2 + 64).min(1500),
    }
}

pub fn ask_prompt(question: &str, conversation: &str, lines: &[ChatLine], nick: &str) -> Prompt {
    let mut system = String::from(
        "You are the assistant inside an IRC chat app. Answer briefly and concretely, in at \
         most 150 words, in plain text without headings or bold. Answer in the language of \
         the question.",
    );
    if !nick.is_empty() {
        system.push_str(&format!(" The user's nickname is {nick}."));
    }
    let user = if lines.is_empty() {
        question.to_string()
    } else {
        format!(
            "Recent messages in {conversation}, for context:\n\n{}\n\nQuestion: {question}",
            transcript(lines)
        )
    };
    Prompt {
        system,
        user,
        max_tokens: 500,
    }
}

/// Tidies model output for a chat window: no Markdown emphasis or headings,
/// no runs of blank lines, and a length limit.
pub fn clean_output(text: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    for line in text.trim().lines() {
        let line = line.trim_end();
        let line = line.trim_start_matches('#').trim_start();
        let line = line.replace("**", "").replace("__", "");
        let line = match line.strip_prefix("* ") {
            Some(rest) => format!("- {rest}"),
            None => line,
        };
        if line.is_empty() && lines.last().is_none_or(String::is_empty) {
            continue;
        }
        lines.push(line);
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    let joined = lines.join("\n");
    match joined.char_indices().nth(MAX_OUTPUT_CHARS) {
        Some((cut, _)) => format!("{}…", &joined[..cut]),
        None => joined,
    }
}

/// The model input for a chat completion with reasoning turned off.
pub fn model_input(prompt: &Prompt) -> Value {
    json!({
        "messages": [
            {"role": "system", "content": prompt.system},
            {"role": "user", "content": prompt.user},
        ],
        "max_completion_tokens": prompt.max_tokens,
        "temperature": 0.3,
        "chat_template_kwargs": {"enable_thinking": false},
    })
}

/// Reads the text and usage from either response shape models use:
/// `choices[0].message.content` or a top-level `response`.
pub fn parse_output(model: &str, output: &Value) -> Option<Completion> {
    let text = output
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .or_else(|| output.get("response").and_then(Value::as_str))?;
    let usage = output.get("usage");
    let number = |key: &str| {
        usage
            .and_then(|usage| usage.get(key))
            .and_then(Value::as_f64)
    };
    Some(Completion {
        text: clean_output(text),
        model: model.to_string(),
        input_tokens: number("prompt_tokens").unwrap_or(0.0) as u32,
        output_tokens: number("completion_tokens").unwrap_or(0.0) as u32,
        neurons: number("neurons").unwrap_or(0.0),
    })
}

#[cfg(target_arch = "wasm32")]
pub use runtime::complete;

#[cfg(target_arch = "wasm32")]
mod runtime {
    use super::{Completion, Prompt, model_input, parse_output};
    use serde::Serialize;
    use serde_json::{Value, json};
    use wasm_bindgen::{JsCast, JsValue};
    use worker::{Env, Error, Result, console_warn};

    /// Runs the prompt on the configured model, then on the fallback model if
    /// the first one fails.
    pub async fn complete(env: &Env, prompt: &Prompt) -> Result<Completion> {
        let primary = env.var("AI_MODEL")?.to_string();
        let fallback = env.var("AI_FALLBACK_MODEL")?.to_string();
        match run(env, &primary, prompt).await {
            Ok(completion) => Ok(completion),
            Err(err) => {
                console_warn!(
                    "{}",
                    json!({"event": "model_failed", "model": primary, "error": err.to_string()})
                );
                run(env, &fallback, prompt).await
            }
        }
    }

    async fn run(env: &Env, model: &str, prompt: &Prompt) -> Result<Completion> {
        let ai = env.ai("AI")?;
        let gateway = env
            .var("AI_GATEWAY")
            .map(|var| var.to_string())
            .unwrap_or_default();
        let input = model_input(prompt);
        let output = if gateway.is_empty() {
            ai.run::<Value, Value>(model, input).await?
        } else {
            run_through_gateway(ai.as_ref(), model, &input, &gateway).await?
        };
        if output
            .pointer("/choices/0/finish_reason")
            .and_then(Value::as_str)
            == Some("length")
        {
            console_warn!("{}", json!({"event": "output_truncated", "model": model}));
        }
        parse_output(model, &output)
            .filter(|completion| !completion.text.is_empty())
            .ok_or_else(|| Error::RustError("the model returned no text".into()))
    }

    /// `Ai::run` takes no options, so the gateway option goes through the
    /// binding's own `run(model, input, options)`.
    async fn run_through_gateway(
        binding: &JsValue,
        model: &str,
        input: &Value,
        gateway: &str,
    ) -> Result<Value> {
        let serializer = serde_wasm_bindgen::Serializer::json_compatible();
        let options = json!({"gateway": {"id": gateway, "skipCache": false, "cacheTtl": 3600}});
        let run: js_sys::Function =
            js_sys::Reflect::get(binding, &JsValue::from_str("run"))?.dyn_into()?;
        let promise: js_sys::Promise = run
            .call3(
                binding,
                &JsValue::from_str(model),
                &input.serialize(&serializer)?,
                &options.serialize(&serializer)?,
            )?
            .dyn_into()?;
        let output = wasm_bindgen_futures::JsFuture::from(promise).await?;
        Ok(serde_wasm_bindgen::from_value(output)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(time: &str, nick: &str, text: &str) -> ChatLine {
        ChatLine {
            time: time.into(),
            nick: nick.into(),
            text: text.into(),
        }
    }

    #[test]
    fn formats_transcripts_and_keeps_the_newest_lines() {
        let lines = vec![
            line("12:00", "alice", "hi"),
            line("12:01", "", "bob joined"),
        ];
        assert_eq!(
            transcript(&lines),
            "[12:00] <alice> hi\n[12:01] * bob joined"
        );

        let many: Vec<ChatLine> = (0..5000)
            .map(|i| line("12:00", "bob", &format!("message number {i}")))
            .collect();
        let text = transcript(&many);
        assert!(text.len() <= MAX_CONTEXT_CHARS);
        assert!(text.ends_with("message number 4999"));
    }

    #[test]
    fn summary_prompt_names_reader_and_language() {
        let prompt = summary_prompt("#rust", &[line("1", "a", "b")], "bob", "Croatian");
        assert!(prompt.system.contains("Croatian"));
        assert!(prompt.system.contains("bob"));
        assert!(prompt.user.starts_with("Conversation in #rust"));
        let default = summary_prompt("#rust", &[], "", "");
        assert!(default.system.contains("English"));
        assert!(!default.system.contains("nickname"));
    }

    #[test]
    fn translate_prompt_scales_its_budget() {
        let short = translate_prompt("bok", "English");
        assert_eq!(short.user, "bok");
        assert!(short.max_tokens >= 64);
        assert_eq!(
            translate_prompt(&"x".repeat(10_000), "English").max_tokens,
            1500
        );
    }

    #[test]
    fn ask_prompt_includes_context_only_when_given() {
        let plain = ask_prompt("what is rust?", "#rust", &[], "");
        assert_eq!(plain.user, "what is rust?");
        let with_context = ask_prompt(
            "what are they discussing?",
            "#rust",
            &[line("1", "a", "async")],
            "bob",
        );
        assert!(with_context.user.contains("<a> async"));
        assert!(
            with_context
                .user
                .ends_with("Question: what are they discussing?")
        );
    }

    #[test]
    fn cleans_markdown_and_blank_runs() {
        let raw = "## Summary\n\n\n* **alice** asked about async\n* bob answered\n\n\n\nDone  \n\n";
        assert_eq!(
            clean_output(raw),
            "Summary\n\n- alice asked about async\n- bob answered\n\nDone"
        );
        let long = "y".repeat(MAX_OUTPUT_CHARS + 10);
        assert!(clean_output(&long).ends_with('…'));
    }

    #[test]
    fn disables_reasoning_in_model_input() {
        let input = model_input(&translate_prompt("bok", "English"));
        assert_eq!(input["chat_template_kwargs"]["enable_thinking"], false);
        assert_eq!(input["messages"][1]["content"], "bok");
    }

    #[test]
    fn parses_both_response_shapes() {
        let chat = json!({
            "choices": [{"message": {"content": "  Good morning everyone  "}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 41, "completion_tokens": 9, "neurons": 0.618}
        });
        let completion = parse_output("m", &chat).unwrap();
        assert_eq!(completion.text, "Good morning everyone");
        assert_eq!((completion.input_tokens, completion.output_tokens), (41, 9));
        assert!((completion.neurons - 0.618).abs() < 1e-9);

        let legacy = json!({"response": "hello"});
        assert_eq!(parse_output("m", &legacy).unwrap().text, "hello");
        assert!(parse_output("m", &json!({"other": 1})).is_none());
    }
}
