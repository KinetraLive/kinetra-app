//! How many outputs may run at once, per plan (pure; owner decision 2026-12-29).
//!
//! - Free runs [`FREE_OUTPUTS`] (every account, old and new), every paid plan (Pro, the Pro
//!   trial, Team, Enterprise) [`PAID_OUTPUTS`]. Paid = the effective entitlements hold anything
//!   beyond the baseline (`core.app`), so a plan name is never read (the license crate says
//!   not to gate on it).
//! - Only outputs that are on count ([`counts`]). A key output whose fill is on counts as
//!   nothing (the pair is one output). DeckLink outputs count only when [`DECKLINK_COUNTS`]
//!   (off while DeckLink is experimental). Browser sources and previews aren't outputs.
//! - The limit applies only when an output is turned on ([`admit`]): outputs that were on stay
//!   on, whatever the plan does later (a trial ending, offline, a lapsed subscription).

use std::collections::HashSet;

use crate::core::model::{OutputConfig, OutputKind, OutputMode};

/// Outputs Kinetra Free runs at once.
pub const FREE_OUTPUTS: usize = 1;
/// Outputs every paid plan runs at once.
pub const PAID_OUTPUTS: usize = 8;
/// Whether DeckLink outputs count toward the limit. Off while DeckLink is experimental; this
/// is the one place to change.
pub const DECKLINK_COUNTS: bool = false;

/// What the license says about outputs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// Any paid plan or trial in effect.
    Paid,
    Free,
}

impl Tier {
    /// From the effective entitlements: `paid` = anything beyond the baseline.
    pub fn of(paid: bool) -> Tier {
        if paid {
            Tier::Paid
        } else {
            Tier::Free
        }
    }

    pub fn limit(self) -> usize {
        match self {
            Tier::Paid => PAID_OUTPUTS,
            Tier::Free => FREE_OUTPUTS,
        }
    }

    pub fn is_free(self) -> bool {
        self == Tier::Free
    }
}

/// Whether `c` counts toward the limit within `list` (its own list, for key pairs).
pub fn counts(c: &OutputConfig, list: &[OutputConfig]) -> bool {
    if !c.enabled {
        return false;
    }
    if c.kind == OutputKind::DeckLink && !DECKLINK_COUNTS {
        return false;
    }
    if c.mode == OutputMode::Key {
        if let Some(fill) = &c.key_of {
            if list.iter().any(|o| &o.id == fill && o.enabled) {
                return false;
            }
        }
    }
    true
}

/// The names of the outputs that count, in list order.
pub fn running_names(list: &[OutputConfig]) -> Vec<String> {
    list.iter()
        .filter(|c| counts(c, list))
        .map(|c| c.name.clone())
        .collect()
}

/// Outputs in use: how many count.
pub fn used(list: &[OutputConfig]) -> usize {
    list.iter().filter(|c| counts(c, list)).count()
}

/// Turns off the outputs in `after` that are turned on (on now, not on in `before`) beyond
/// `limit`, in list order (fills and single outputs first, then keys, so a key sees its fill's
/// fate); returns their ids. Outputs on in `before` stay on even above the limit. A new key
/// whose fill was refused here is refused too (a key alone isn't what was asked for).
pub fn admit(before: &[OutputConfig], after: &mut [OutputConfig], limit: usize) -> Vec<String> {
    let was_on: HashSet<&str> = before
        .iter()
        .filter(|c| c.enabled)
        .map(|c| c.id.as_str())
        .collect();
    let mut accepted: HashSet<String> = after
        .iter()
        .filter(|c| c.enabled && was_on.contains(c.id.as_str()))
        .map(|c| c.id.clone())
        .collect();
    let order: Vec<usize> = (0..after.len())
        .filter(|&i| after[i].mode != OutputMode::Key)
        .chain((0..after.len()).filter(|&i| after[i].mode == OutputMode::Key))
        .collect();
    let mut refused: Vec<String> = Vec::new();
    for i in order {
        let c = &after[i];
        if !c.enabled || accepted.contains(&c.id) {
            continue;
        }
        let fill_refused =
            c.mode == OutputMode::Key && c.key_of.as_ref().is_some_and(|f| refused.contains(f));
        let fits = !fill_refused && {
            let trial: Vec<OutputConfig> = after
                .iter()
                .map(|o| {
                    let mut o = o.clone();
                    o.enabled = accepted.contains(&o.id) || o.id == c.id;
                    o
                })
                .collect();
            used(&trial) <= limit.max(used_of(&trial, &accepted))
        };
        if fits {
            accepted.insert(c.id.clone());
        } else {
            refused.push(c.id.clone());
        }
    }
    for c in after.iter_mut() {
        if c.enabled && !accepted.contains(&c.id) {
            c.enabled = false;
        }
    }
    // Ids in list order.
    let refused_set: HashSet<String> = refused.into_iter().collect();
    after
        .iter()
        .filter(|c| refused_set.contains(&c.id))
        .map(|c| c.id.clone())
        .collect()
}

/// How many of `accepted` count in `list` (already on: never refused for being above the
/// limit, so a turn-on that adds nothing to the count, such as a key for a fill that's on, still
/// fits).
fn used_of(list: &[OutputConfig], accepted: &HashSet<String>) -> usize {
    list.iter()
        .filter(|c| accepted.contains(&c.id) && counts(c, list))
        .count()
}

#[cfg(test)]
mod tests;
