use fancy_regex::{Captures, Regex};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

const PUNCT_ATTACH_SYMBOLS: &[&str] = &["?", "!", ",", ".", ";", ":"];
const SYMBOL_TOKENS: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AliasConfig {
    pub hotwords: Vec<String>,
    pub initial_prompt: Option<String>,
    pub aliases: HashMap<String, String>,
}

impl AliasConfig {
    pub fn combined_prompt(&self) -> Option<String> {
        let mut parts = Vec::new();
        if let Some(p) = &self.initial_prompt {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                parts.push(trimmed.to_string());
            }
        }
        if !self.hotwords.is_empty() {
            let prompt_low = self
                .initial_prompt
                .as_deref()
                .unwrap_or("")
                .to_lowercase();
            let hw = self
                .hotwords
                .iter()
                .map(|s| s.trim())
                .filter(|s| !s.is_empty() && !prompt_low.contains(&s.to_lowercase()))
                .collect::<Vec<_>>()
                .join(", ");
            if !hw.is_empty() {
                parts.push(hw);
            }
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" "))
        }
    }
}

pub struct CompiledRule {
    pub pattern: Regex,
    pub replacement: String,
}

#[derive(Default)]
pub struct CompiledAliases {
    pub rules: Vec<CompiledRule>,
}

fn compile_alias_pattern(phrase: &str, replacement: &str) -> Option<Regex> {
    if phrase.is_empty() {
        return None;
    }
    let first = phrase.chars().next()?;
    let last = phrase.chars().last()?;

    let regex_src = if last.is_whitespace() && !phrase.trim_end().is_empty() {
        let prefix = if first.is_alphanumeric() {
            r"(?<!\w)"
        } else {
            ""
        };
        let body = format!("{}{}", fancy_regex::escape(phrase.trim_end()), r"[,\s]+");
        format!("(?i){}{}", prefix, body)
    } else if PUNCT_ATTACH_SYMBOLS.contains(&replacement) {
        let prefix = if first.is_alphanumeric() {
            format!(
                r"(?:\s+(?={})|(?<!\w))",
                fancy_regex::escape(&first.to_string())
            )
        } else {
            r"\s*".to_string()
        };
        let body = fancy_regex::escape(phrase);
        let suffix = r"(?!\w)(?:[,.](?=\s|$))?";
        format!("(?i){}{}{}", prefix, body, suffix)
    } else {
        let prefix = if first.is_alphanumeric() {
            r"(?<!\w)"
        } else {
            ""
        };
        let body = fancy_regex::escape(phrase);
        let mut suffix = if last.is_alphanumeric() || last == '.' {
            r"(?!\w)".to_string()
        } else {
            String::new()
        };
        if !replacement.is_empty() && replacement.chars().all(|ch| SYMBOL_TOKENS.contains(ch)) {
            suffix.push_str(r"(?:[,.](?=\s|$))?");
        }
        format!("(?i){}{}{}", prefix, body, suffix)
    };

    Regex::new(&regex_src).ok()
}

impl CompiledAliases {
    pub fn compile(cfg: &AliasConfig) -> Self {
        let mut items: Vec<(&String, &String)> = cfg
            .aliases
            .iter()
            .filter(|(k, _)| !k.is_empty())
            .collect();
        items.sort_by(|a, b| {
            b.0.chars()
                .count()
                .cmp(&a.0.chars().count())
                .then_with(|| a.0.cmp(b.0))
        });

        let rules = items
            .into_iter()
            .filter_map(|(k, v)| {
                compile_alias_pattern(k, v).map(|pattern| CompiledRule {
                    pattern,
                    replacement: v.clone(),
                })
            })
            .collect();

        Self { rules }
    }

    pub fn apply(&self, text: &str) -> String {
        if text.is_empty() || self.rules.is_empty() {
            return text.to_string();
        }
        let mut out = text.to_string();
        for rule in &self.rules {
            let rep = rule.replacement.as_str();
            out = rule
                .pattern
                .replace_all(&out, |_: &Captures| rep)
                .into_owned();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::DEFAULT_ALIAS_JSON;

    fn compiled_default() -> CompiledAliases {
        let cfg: AliasConfig = serde_json::from_str(DEFAULT_ALIAS_JSON).expect("valid alias.json");
        CompiledAliases::compile(&cfg)
    }

    #[test]
    fn handles_slashes_and_question_marks() {
        let c = compiled_default();
        assert_eq!(c.apply("D colon sign backward slash controller"), "D: \\controller");
        assert_eq!(c.apply("forward slash home"), "/home");
        assert_eq!(c.apply("a forward slash b"), "a /b");
        assert_eq!(c.apply("what is this question mark"), "what is this?");
        assert_eq!(c.apply("hello comma world period sign"), "hello, world.");
    }

    #[test]
    fn handles_cli_aliases_and_symbols() {
        let c = compiled_default();
        assert_eq!(c.apply("c-d D colon backslash controller"), "cd D colon \\controller");
        assert_eq!(c.apply("run a-g-y now"), "run agy now");
        assert_eq!(c.apply("open anti gravity"), "open Antigravity");
        assert_eq!(c.apply("dollar sign 100"), "$ 100");
        assert_eq!(
            c.apply("open curly brace x close curly brace"),
            "{ x }"
        );
    }
}
