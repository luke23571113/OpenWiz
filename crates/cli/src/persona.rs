use std::fmt;

use serde_json::Value;

pub const SCHEMA: &str = "openwiz.persona.v1";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    FilmAi,
    Character,
    Pro,
    Fun,
}

impl Family {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FilmAi => "film-ai",
            Self::Character => "character",
            Self::Pro => "pro",
            Self::Fun => "fun",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Speech {
    voice_id: String,
    pace: f64,
}

impl Speech {
    pub fn voice_id(&self) -> &str {
        &self.voice_id
    }

    pub fn pace(&self) -> f64 {
        self.pace
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Persona {
    id: String,
    name: String,
    family: Family,
    vibe: String,
    tone: String,
    vocabulary: Vec<String>,
    greeting: String,
    sign_off: String,
    error_style: String,
    docs_tone: String,
    speech: Speech,
}

impl Persona {
    pub fn from_json_bytes(_bytes: &[u8]) -> Result<Self, PersonaError> {
        Ok(Self {
            id: String::new(),
            name: String::new(),
            family: Family::FilmAi,
            vibe: String::new(),
            tone: String::new(),
            vocabulary: Vec::new(),
            greeting: String::new(),
            sign_off: String::new(),
            error_style: String::new(),
            docs_tone: String::new(),
            speech: Speech {
                voice_id: String::new(),
                pace: 1.0,
            },
        })
    }

    pub fn from_json_str(text: &str) -> Result<Self, PersonaError> {
        Self::from_json_bytes(text.as_bytes())
    }

    pub fn from_value(_value: &Value) -> Result<Self, PersonaError> {
        Self::from_json_bytes(b"{}")
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn family(&self) -> Family {
        self.family
    }

    pub fn vibe(&self) -> &str {
        &self.vibe
    }

    pub fn tone(&self) -> &str {
        &self.tone
    }

    pub fn vocabulary(&self) -> &[String] {
        &self.vocabulary
    }

    pub fn greeting(&self) -> &str {
        &self.greeting
    }

    pub fn sign_off(&self) -> &str {
        &self.sign_off
    }

    pub fn error_style(&self) -> &str {
        &self.error_style
    }

    pub fn docs_tone(&self) -> &str {
        &self.docs_tone
    }

    pub fn speech(&self) -> &Speech {
        &self.speech
    }

    pub fn framing_for(&self, _surface: Surface) -> Framing<'_> {
        Framing {
            before: "",
            after: "",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Surface {
    Message,
    Error,
    Help,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MessageParts<'a> {
    pub facts: &'a str,
    pub next_command: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Framing<'a> {
    pub before: &'a str,
    pub after: &'a str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Styled,
    PlainFallback,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rendered {
    pub text: String,
    pub mode: RenderMode,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersonaError {
    InvalidJson(String),
    NotAnObject(&'static str),
    MissingField(&'static str),
    UnknownField(String),
    InvalidField {
        field: &'static str,
        reason: &'static str,
    },
}

impl fmt::Display for PersonaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidJson(err) => write!(f, "invalid persona JSON: {err}"),
            Self::NotAnObject(field) => write!(f, "{field} must be a JSON object"),
            Self::MissingField(field) => write!(f, "missing required persona field {field}"),
            Self::UnknownField(field) => write!(f, "unnamed persona style field {field}"),
            Self::InvalidField { field, reason } => write!(f, "invalid persona field {field}: {reason}"),
        }
    }
}

impl std::error::Error for PersonaError {}

pub fn render_plain(parts: MessageParts<'_>) -> String {
    format!("{}{}", parts.facts, parts.next_command)
}

pub fn preserve_or_fallback(_parts: MessageParts<'_>, candidate: &str) -> Rendered {
    Rendered {
        text: candidate.to_owned(),
        mode: RenderMode::Styled,
    }
}

pub fn render_with_framing(parts: MessageParts<'_>, _framing: Framing<'_>) -> Rendered {
    Rendered {
        text: render_plain(parts),
        mode: RenderMode::PlainFallback,
    }
}

pub fn render(persona: &Persona, surface: Surface, parts: MessageParts<'_>) -> Rendered {
    render_with_framing(parts, persona.framing_for(surface))
}

pub fn render_from_json(
    persona_json: &[u8],
    surface: Surface,
    parts: MessageParts<'_>,
) -> Result<Rendered, PersonaError> {
    let persona = Persona::from_json_bytes(persona_json)?;
    Ok(render(&persona, surface, parts))
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    const PERSONA_FIXTURE: &str = include_str!("../../../contracts/fixtures/persona/persona.json");
    const BROKEN_FIXTURE: &str = include_str!("../../../contracts/fixtures/persona/broken.json");
    const RENDERING_FIXTURE: &str =
        include_str!("../../../contracts/fixtures/persona/rendering.json");

    fn mutate_case(base: &Value, case: &Value) -> Value {
        let mut doc = base.clone();
        let path = case["path"].as_array().expect("case path array");
        let mut cursor = &mut doc;
        for segment in &path[..path.len() - 1] {
            let key = segment.as_str().expect("path segment");
            cursor = cursor
                .as_object_mut()
                .expect("parent object")
                .get_mut(key)
                .expect("parent field");
        }
        let leaf = path[path.len() - 1].as_str().expect("leaf key");
        let map = cursor.as_object_mut().expect("target object");
        match case.get("value") {
            Some(value) => {
                map.insert(leaf.to_owned(), value.clone());
            }
            None => {
                map.remove(leaf);
            }
        }
        doc
    }

    #[test]
    fn valid_persona_fixture_and_all_families_validate() {
        let persona = Persona::from_json_str(PERSONA_FIXTURE).expect("valid fixture");
        assert_eq!(persona.id(), "syn-quill-relay");
        assert_eq!(persona.name(), "Synthetic Quill Relay");
        assert_eq!(persona.family(), Family::FilmAi);
        assert_eq!(persona.greeting(), "Ready when you are.");
        assert_eq!(persona.sign_off(), "");
        assert_eq!(persona.speech().voice_id(), "syn-local-voice");
        assert_eq!(persona.speech().pace(), 1.0);

        let base: Value = serde_json::from_str(PERSONA_FIXTURE).expect("fixture json");
        for (raw, expected) in [
            ("film-ai", Family::FilmAi),
            ("character", Family::Character),
            ("pro", Family::Pro),
            ("fun", Family::Fun),
        ] {
            let mut variant = base.clone();
            variant["family"] = json!(raw);
            let parsed = Persona::from_value(&variant).expect("valid family");
            assert_eq!(parsed.family(), expected);
            assert_eq!(parsed.family().as_str(), raw);
        }
    }

    #[test]
    fn broken_persona_fixtures_unnamed_fields_and_duplicate_keys_are_refused() {
        let base: Value = serde_json::from_str(PERSONA_FIXTURE).expect("fixture json");
        let cases: Vec<Value> = serde_json::from_str(BROKEN_FIXTURE).expect("broken json");
        let persona_cases: Vec<&Value> = cases
            .iter()
            .filter(|c| c["kind"].as_str() == Some("persona"))
            .collect();
        assert_eq!(persona_cases.len(), 23);

        for case in persona_cases {
            let rule = case["rule"].as_str().expect("rule");
            let broken = mutate_case(&base, case);
            let bytes = serde_json::to_vec(&broken).expect("serialize");
            let parts = MessageParts {
                facts: "syn-status: ready\n",
                next_command: "Next: syn-check\n",
            };
            let err = render_from_json(&bytes, Surface::Message, parts)
                .expect_err(&format!("must refuse: {rule}"));
            let leaf = case["path"]
                .as_array()
                .and_then(|p| p.last())
                .and_then(Value::as_str)
                .unwrap_or("");
            if matches!(
                leaf,
                "rules"
                    | "permissions"
                    | "tools"
                    | "facts"
                    | "next_command"
                    | "json_output"
                    | "record"
                    | "contract"
                    | "likeness"
                    | "reference_audio"
            ) {
                assert!(
                    matches!(err, PersonaError::UnknownField(_)),
                    "expected UnknownField for {rule}, got {err:?}"
                );
            }
        }

        let dup_json = br#"{"schema":"openwiz.persona.v1","id":"syn-a","id":"syn-b","name":"Syn","family":"pro","vibe":"v","tone":"t","vocabulary":[],"greeting":"","sign_off":"","error_style":"e","docs_tone":"d","speech":{"voice_id":"v1","pace":1}}"#;
        assert!(matches!(
            Persona::from_json_bytes(dup_json),
            Err(PersonaError::InvalidJson(_))
        ));
    }

    #[test]
    fn rendering_preserves_fixture_bytes_whitespace_quoting_and_order() {
        let fixture: Value = serde_json::from_str(RENDERING_FIXTURE).expect("rendering json");
        let source = &fixture["source"];
        let styled = &fixture["styled"];
        let parts = MessageParts {
            facts: source["facts"].as_str().expect("facts"),
            next_command: source["next_command"].as_str().expect("next_command"),
        };

        let rendered = render_with_framing(
            parts,
            Framing {
                before: styled["framing"].as_str().expect("styled framing"),
                after: "",
            },
        );
        assert_eq!(rendered.mode, RenderMode::Styled);
        assert_eq!(
            rendered.text.as_bytes(),
            format!(
                "{}\n{}{}",
                styled["framing"].as_str().unwrap(),
                parts.facts,
                parts.next_command
            )
            .as_bytes()
        );

        let persona = Persona::from_json_str(PERSONA_FIXTURE).expect("valid fixture");
        let quoted_parts = MessageParts {
            facts: "  leading:  02\t\r\nquote: \"a 'b'\"\r\n",
            next_command: "Next: openwiz show --flag 'two  spaces' \"quoted \\\"arg\\\"\"\r\n",
        };
        for (surface, expected_before) in [
            (Surface::Message, persona.greeting()),
            (Surface::Error, persona.error_style()),
            (Surface::Help, persona.greeting()),
        ] {
            let out = render(&persona, surface, quoted_parts);
            assert_eq!(out.mode, RenderMode::Styled);
            let facts_at = out
                .text
                .find(quoted_parts.facts)
                .expect("facts preserved byte-for-byte");
            let next_at = out
                .text
                .find(quoted_parts.next_command)
                .expect("next_command preserved byte-for-byte");
            assert!(facts_at < next_at);
            assert_eq!(facts_at + quoted_parts.facts.len(), next_at);
            assert!(out.text[..facts_at].starts_with(expected_before));
        }

        let no_eol = MessageParts {
            facts: "count:  02",
            next_command: "Next: openwiz ls --limit '10'",
        };
        let with_after = render_with_framing(
            no_eol,
            Framing {
                before: "Ready.",
                after: "Standing by.",
            },
        );
        assert_eq!(with_after.mode, RenderMode::Styled);
        assert_eq!(
            with_after.text,
            "Ready.\ncount:  02\nNext: openwiz ls --limit '10'\nStanding by."
        );
    }

    #[test]
    fn fallback_to_plain_when_bytes_order_or_framing_safety_break() {
        let fixture: Value = serde_json::from_str(RENDERING_FIXTURE).expect("rendering json");
        let source = &fixture["source"];
        let styled = &fixture["styled"];
        let parts = MessageParts {
            facts: source["facts"].as_str().expect("facts"),
            next_command: source["next_command"].as_str().expect("next_command"),
        };
        let plain = render_plain(parts);
        let broken_cases = fixture["broken"].as_array().expect("broken array");

        for case in broken_cases {
            let field = case["path"][0].as_str().expect("field");
            if field != "facts" && field != "next_command" {
                continue;
            }
            let mutated = mutate_case(styled, case);
            let bad_candidate = format!(
                "{}\n{}{}",
                mutated["framing"].as_str().unwrap(),
                mutated["facts"].as_str().unwrap(),
                mutated["next_command"].as_str().unwrap(),
            );
            let out = preserve_or_fallback(parts, &bad_candidate);
            assert_eq!(out.mode, RenderMode::PlainFallback, "field {field}");
            assert_eq!(out.text.as_bytes(), plain.as_bytes(), "field {field}");
        }

        let swapped = format!("{}{}", parts.next_command, parts.facts);
        let out = preserve_or_fallback(parts, &swapped);
        assert_eq!(out.mode, RenderMode::PlainFallback);
        assert_eq!(out.text.as_bytes(), plain.as_bytes());

        let interleaved = format!("{}interjected\n{}", parts.facts, parts.next_command);
        let out = preserve_or_fallback(parts, &interleaved);
        assert_eq!(out.mode, RenderMode::PlainFallback);
        assert_eq!(out.text.as_bytes(), plain.as_bytes());

        let fused = format!("Prefix {plain}");
        let out = preserve_or_fallback(parts, &fused);
        assert_eq!(out.mode, RenderMode::PlainFallback);
        assert_eq!(out.text.as_bytes(), plain.as_bytes());

        let ansi = render_with_framing(
            parts,
            Framing {
                before: "\u{001b}[31mAlert\u{001b}[0m",
                after: "",
            },
        );
        assert_eq!(ansi.mode, RenderMode::PlainFallback);
        assert_eq!(ansi.text.as_bytes(), plain.as_bytes());

        let bidi = render_with_framing(
            parts,
            Framing {
                before: "Ready",
                after: "\u{202E}spoof",
            },
        );
        assert_eq!(bidi.mode, RenderMode::PlainFallback);
        assert_eq!(bidi.text.as_bytes(), plain.as_bytes());
    }
}
