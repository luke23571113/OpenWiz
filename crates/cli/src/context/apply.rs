//! Apply a recommendation for this project, and undo it (#4903, CW5).
//!
//! Stub: refuses both with a clear not-yet answer and changes nothing.
use super::report::{Answer, AnswerKind, Outcome, Refusal, SCHEMA};
use super::{Context, EXIT_REFUSED};

/// Without `yes` a preview; with it the change and its undo record (CW5).
pub fn apply(_context: &Context, id: &str, _yes: bool) -> (i32, Answer) {
    not_built(AnswerKind::Apply, id)
}

/// Restores the setting an apply changed, byte for byte (CW5).
pub fn undo(_context: &Context, id: &str) -> (i32, Answer) {
    not_built(AnswerKind::Undo, id)
}

fn not_built(kind: AnswerKind, id: &str) -> (i32, Answer) {
    let what = match kind {
        AnswerKind::Apply => "Apply",
        AnswerKind::Undo => "Undo",
    };
    (
        EXIT_REFUSED,
        Answer {
            schema: SCHEMA,
            kind,
            id: id.to_owned(),
            outcome: Outcome::Refused {
                reason: Refusal::NotBuilt,
                message: format!(
                    "{what} isn't built in this OpenWiz version yet; nothing was changed."
                ),
            },
        },
    )
}
