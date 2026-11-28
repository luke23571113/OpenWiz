use serde::{Deserialize, Deserializer};
use std::collections::BTreeMap;

#[derive(Deserialize)]
pub struct OfferedModels {
    schema: String,
    state: OfferedState,
    harnesses: Vec<Harness>,
}

#[derive(Deserialize)]
struct OfferedState {
    kind: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Harness {
    #[serde(rename = "harness")]
    _harness: String,
    provider: String,
    models: Vec<Model>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Model {
    model: String,
    efforts: Vec<String>,
}

#[derive(Deserialize)]
struct Current {
    roles: BTreeMap<String, Role>,
    accounts: BTreeMap<String, Account>,
    drivers: BTreeMap<String, bool>,
}

#[derive(Deserialize)]
struct Account {
    harness: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Role {
    Choice(Choice),
    State(serde::de::IgnoredAny),
}

#[derive(Deserialize)]
struct Choice {
    #[serde(flatten)]
    primary: Pick,
    fallback: Vec<Pick>,
}

#[derive(Deserialize)]
struct Pick {
    harness: String,
    model: String,
    effort: String,
}

pub fn check<'de, D: Deserializer<'de> + Clone>(
    document: D,
    offered: Option<&OfferedModels>,
    installed: impl Fn(&str) -> bool,
) -> Result<(), &'static str> {
    super::read(document.clone())?;
    let current = Current::deserialize(document).map_err(|_| "Invalid settings shape.")?;
    if current.drivers.keys().any(|driver| !installed(driver)) {
        return Err("A settings driver is not installed.");
    }
    if current.accounts.is_empty() {
        return Ok(());
    }
    let offered = offered
        .filter(|snapshot| {
            snapshot.schema == "openwiz.models-offered.v1" && snapshot.state.kind == "offered"
        })
        .ok_or("Cannot read an offered models snapshot.")?;
    for account in current.accounts.values() {
        if !offered
            .harnesses
            .iter()
            .any(|row| row.provider == account.harness)
        {
            return Err("Unknown harness in settings.");
        }
    }
    for role in current.roles.values() {
        if let Role::Choice(choice) = role {
            for pick in std::iter::once(&choice.primary).chain(&choice.fallback) {
                if !offered.harnesses.iter().any(|harness| {
                    harness.provider == pick.harness
                        && harness.models.iter().any(|model| {
                            model.model == pick.model && model.efforts.contains(&pick.effort)
                        })
                }) {
                    return Err("A settings model or effort is not offered by its harness.");
                }
            }
        }
    }
    Ok(())
}
