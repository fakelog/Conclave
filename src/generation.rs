//! Explicit per-account text-generation configuration (BotArk API settings MIT).
//! No implicit tools, search, or unbounded context. Integer thousandths keeps
//! persisted account pins exactly comparable and avoids NaN/float ambiguity.
use crate::{Account, Error, Message, Provider, Result, Role};
use serde_json::{Value, json};
pub fn supported(p: Provider) -> bool {
    matches!(
        p,
        Provider::OpenAiCompatible
            | Provider::GrokApi
            | Provider::Hermes
            | Provider::GeminiApi
            | Provider::Qwen
            | Provider::Doubao
    )
}
pub fn validate(a: &Account) -> Result<()> {
    if (a.system_instruction.is_some() || a.temperature_milli.is_some()) && !supported(a.provider) {
        return Err(Error::Invalid(
            "provider does not support API generation settings",
        ));
    }
    if a.temperature_milli.is_some_and(|v| v > 2000) {
        return Err(Error::Invalid("temperature must be 0–2"));
    }
    if a.system_instruction.as_ref().is_some_and(|v| {
        v.len() > 8000
            || v.chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    }) {
        return Err(Error::Invalid("system instruction"));
    }
    Ok(())
}
pub fn parse_temperature(raw: &str) -> Result<Option<u16>> {
    let raw = raw.trim();
    if raw.is_empty() || raw == "default" {
        return Ok(None);
    }
    let (whole, fraction) = raw.split_once('.').unwrap_or((raw, ""));
    if !matches!(whole, "0" | "1" | "2")
        || fraction.len() > 3
        || !fraction.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(Error::Invalid(
            "temperature must use 0–2 with up to three decimal places",
        ));
    }
    let whole: u16 = whole.parse().map_err(|_| Error::Invalid("temperature"))?;
    let fraction: u16 = if fraction.is_empty() {
        0
    } else {
        fraction
            .parse::<u16>()
            .map_err(|_| Error::Invalid("temperature"))?
            * 10u16.pow(3 - fraction.len() as u32)
    };
    let value = whole * 1000 + fraction;
    if value > 2000 {
        return Err(Error::Invalid("temperature must be 0–2"));
    }
    Ok(Some(value))
}
impl Account {
    pub fn set_generation(&mut self, model: &str, temperature: &str, system: &str) -> Result<()> {
        if !supported(self.provider) {
            return Err(Error::Unsupported);
        }
        let mut next = self.clone();
        next.model = model.trim().into();
        next.temperature_milli = parse_temperature(temperature)?;
        next.system_instruction = (!system.trim().is_empty()).then_some(system.to_owned());
        next.validate()?;
        *self = next;
        Ok(())
    }
}
fn history_text(m: &Message) -> std::borrow::Cow<'_, str> {
    if m.image.is_some() {
        format!("{}\n[An image was attached to this turn; image pixels are not included in this later context.]",m.text).into()
    } else {
        m.text.as_str().into()
    }
}
pub(crate) fn openai_body(a: &Account, history: &[&Message], stream: bool) -> Result<Value> {
    validate(a)?;
    let mut messages = vec![];
    if let Some(system) = &a.system_instruction {
        messages.push(json!({"role":"system","content":system}));
    }
    messages.extend(history.iter().map(|m|json!({"role":match m.role{Role::User=>"user",Role::Assistant=>"assistant",Role::System=>"system"},"content":history_text(m)})));
    let mut body = json!({"model":a.model,"messages":messages,"stream":stream});
    if let Some(milli) = a.temperature_milli {
        body["temperature"] = json!(f64::from(milli) / 1000.0);
    }
    Ok(body)
}
pub(crate) fn gemini_body(a: &Account, history: &[&Message]) -> Result<Value> {
    validate(a)?;
    let contents:Vec<_>=history.iter().filter(|m|m.role!=Role::System).map(|m|json!({"role":if m.role==Role::User{"user"}else{"model"},"parts":[{"text":history_text(m)}]})).collect();
    let mut body = json!({"contents":contents});
    if let Some(system) = &a.system_instruction {
        body["systemInstruction"] = json!({"parts":[{"text":system}]});
    }
    if let Some(milli) = a.temperature_milli {
        body["generationConfig"] = json!({"temperature":f64::from(milli)/1000.0});
    }
    Ok(body)
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::Delivery;
    #[test]
    fn exact_settings_and_legacy_default() {
        for (raw, want) in [
            ("default", None),
            ("0", Some(0)),
            ("0.05", Some(50)),
            ("1.125", Some(1125)),
            ("2.000", Some(2000)),
        ] {
            assert_eq!(parse_temperature(raw).unwrap(), want);
        }
        for raw in ["2.001", "NaN", "1e0", "-0.5", ".5", "1.0001"] {
            assert!(parse_temperature(raw).is_err());
        }
        let mut a = Account::new(
            "fixture",
            Provider::OpenAiCompatible,
            Provider::OpenAiCompatible.default_url(),
            "test",
        )
        .unwrap();
        let msg = Message::new(Role::User, "prompt".into(), None, Delivery::Accepted).unwrap();
        assert!(
            openai_body(&a, &[&msg], false)
                .unwrap()
                .get("temperature")
                .is_none()
        );
        a.set_generation("new-model", "0.125", "system").unwrap();
        let body = openai_body(&a, &[&msg], true).unwrap();
        assert_eq!(body["temperature"], 0.125);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "prompt");
        assert_eq!(body["model"], "new-model");
        let before = a.clone();
        assert!(a.set_generation("different", "NaN", "bad").is_err());
        assert_eq!(a, before);
        let mut g = Account::new(
            "gem",
            Provider::GeminiApi,
            Provider::GeminiApi.default_url(),
            "test",
        )
        .unwrap();
        g.set_generation("gemini", "1.5", "system").unwrap();
        let body = gemini_body(&g, &[&msg]).unwrap();
        assert_eq!(body["generationConfig"]["temperature"], 1.5);
        assert_eq!(body["systemInstruction"]["parts"][0]["text"], "system");
        assert_eq!(
            serde_json::from_value::<Account>(serde_json::to_value(g.clone()).unwrap()).unwrap(),
            g
        );
    }
}
