//! What each agent loads before the user types (#4895, CW2).
//!
//! Stub: this build reads no agent folder, so every agent is honestly
//! `unknown` (`not-read`), never `not-installed` and never empty. CW2 replaces
//! this with the contract's loading rules per agent ("What loads").
use super::Context;
use super::report::{AgentEntry, AgentName, AgentState, AgentUnknown};

/// One entry per agent, in the contract's order: `claude-code`, then `codex`.
/// Each skill item is returned with triggers `unknown` (`not-read`) for
/// `triggers::fill` to set.
pub fn agents(_context: &Context) -> Vec<AgentEntry> {
    AgentName::ALL
        .into_iter()
        .map(|agent| AgentEntry {
            agent,
            state: AgentState::Unknown {
                reason: AgentUnknown::NotRead,
            },
        })
        .collect()
}
