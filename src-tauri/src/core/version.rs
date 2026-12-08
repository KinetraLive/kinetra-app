//! Version order for the update dialog (`core::update_offer`): which feed versions are newer than
//! the running one or than the version the user chose to stay on. Semantic-versioning precedence:
//! `major.minor.patch`, then the prerelease (a release is newer than its prereleases;
//! dot-separated ids, numbers compared as numbers and before text). A leading `v` and build
//! metadata (`+…`) are ignored. Kinetra's versions: `0.2.0`, `0.1.0-canary.20261207.84`.

use std::cmp::Ordering;

#[derive(Debug, PartialEq, Eq)]
struct Parsed<'a> {
    core: [u64; 3],
    pre: Vec<&'a str>,
}

fn parse(v: &str) -> Option<Parsed<'_>> {
    let v = v.trim().trim_start_matches('v');
    let v = v.split_once('+').map_or(v, |(a, _)| a);
    let (core, pre) = match v.split_once('-') {
        Some((c, p)) => (c, p.split('.').collect::<Vec<_>>()),
        None => (v, Vec::new()),
    };
    if pre.iter().any(|p| p.is_empty()) {
        return None;
    }
    let mut parts = core.split('.');
    let mut out = [0u64; 3];
    for slot in &mut out {
        *slot = parts.next()?.parse().ok()?;
    }
    if parts.next().is_some() {
        return None;
    }
    Some(Parsed { core: out, pre })
}

fn cmp_id(a: &str, b: &str) -> Ordering {
    match (a.parse::<u64>(), b.parse::<u64>()) {
        (Ok(x), Ok(y)) => x.cmp(&y),
        (Ok(_), Err(_)) => Ordering::Less,
        (Err(_), Ok(_)) => Ordering::Greater,
        (Err(_), Err(_)) => a.cmp(b),
    }
}

/// The order of two versions; `None` when either isn't a version.
pub fn compare(a: &str, b: &str) -> Option<Ordering> {
    let (a, b) = (parse(a)?, parse(b)?);
    let by_core = a.core.cmp(&b.core);
    if by_core != Ordering::Equal {
        return Some(by_core);
    }
    Some(match (a.pre.is_empty(), b.pre.is_empty()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Greater,
        (false, true) => Ordering::Less,
        (false, false) => {
            for (x, y) in a.pre.iter().zip(&b.pre) {
                let o = cmp_id(x, y);
                if o != Ordering::Equal {
                    return Some(o);
                }
            }
            a.pre.len().cmp(&b.pre.len())
        }
    })
}

/// Whether `a` is newer than `b`. Something that isn't a version is newer only when it differs
/// (so a malformed feed can't hide an update, nor offer the same one twice).
pub fn newer(a: &str, b: &str) -> bool {
    match compare(a, b) {
        Some(o) => o == Ordering::Greater,
        None => a.trim().trim_start_matches('v') != b.trim().trim_start_matches('v'),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn releases_and_prereleases_sort_like_semver() {
        let ordered = [
            "0.1.0-canary.20261206.82",
            "0.1.0-canary.20261207.9",
            "0.1.0-canary.20261207.84",
            "0.1.0",
            "0.1.1",
            "0.2.0-beta.1",
            "0.2.0-beta.1.1",
            "0.2.0-beta.x",
            "0.2.0",
            "v0.10.0",
            "1.0.0+build.5",
        ];
        for w in ordered.windows(2) {
            assert_eq!(
                compare(w[0], w[1]),
                Some(Ordering::Less),
                "{} < {}",
                w[0],
                w[1]
            );
            assert!(newer(w[1], w[0]) && !newer(w[0], w[1]));
        }
        assert_eq!(compare("v0.2.0", "0.2.0"), Some(Ordering::Equal));
        assert!(!newer("0.2.0", "v0.2.0"));
    }

    #[test]
    fn something_that_is_not_a_version_is_newer_only_when_it_differs() {
        for bad in ["", "0.2", "0.2.0.1", "x.y.z", "0.2.0-", "0.2.0-a..b"] {
            assert_eq!(compare(bad, "0.2.0"), None, "{bad}");
        }
        assert!(newer("weird", "0.2.0"));
        assert!(!newer("weird", "weird"));
    }
}
