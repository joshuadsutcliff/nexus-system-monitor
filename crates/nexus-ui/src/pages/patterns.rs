//! Sensor pattern grammar and pure matcher. No dependency on the page model.
//!
//! ```text
//! selector   := include (WS exclude)*
//! include    := path
//! exclude    := "!" path
//! path       := segment "/" segment "/" segment
//! segment    := named-group | glob
//! named-group:= "[" name "]"
//! glob       := ( literal | "*" | "?" )+
//! ```
//!
//! `*` matches any run of characters inside one segment (never `/`), `?` matches one
//! character. Matching is case-sensitive. A named group resolves through a
//! [`NamedGroups`] table owned by the caller. An unknown group matches nothing.

use crate::faces::{SensorDescriptor, SensorPath};
use std::collections::BTreeMap;

pub const MAX_PATTERN_LEN: usize = 256;
pub const MAX_EXCLUDES: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PatternError {
    #[error("pattern is empty")]
    Empty,
    #[error("pattern is longer than {MAX_PATTERN_LEN} characters")]
    TooLong,
    #[error("pattern has more than {MAX_EXCLUDES} exclusions")]
    TooManyExcludes,
    #[error("pattern must start with an include path, not an exclusion")]
    StartsWithExclude,
    #[error("`{0}` must start with `!` to be an exclusion")]
    ExpectedExclude(String),
    #[error("`{0}` needs exactly three segments (category/instance/metric)")]
    SegmentCount(String),
    #[error("`{0}` has an empty segment")]
    EmptySegment(String),
    #[error("`{0}` has a bad named group (use [name] as a whole segment)")]
    BadGroup(String),
    #[error("`{0}` has an illegal character `{1}`")]
    IllegalChar(String, char),
}

/// Resolves `[name]` segments. The table lives on the collector side.
pub trait NamedGroups {
    /// `Some(true/false)` when the group is known, `None` when it is not.
    fn contains(&self, group: &str, segment_value: &str) -> Option<bool>;
}

/// No groups known: every `[name]` segment matches nothing.
pub struct NoGroups;

impl NamedGroups for NoGroups {
    fn contains(&self, _: &str, _: &str) -> Option<bool> {
        None
    }
}

/// Simple table: group name to the segment values it contains.
#[derive(Debug, Default, Clone)]
pub struct GroupTable(pub BTreeMap<String, Vec<String>>);

impl NamedGroups for GroupTable {
    fn contains(&self, group: &str, v: &str) -> Option<bool> {
        self.0.get(group).map(|m| m.iter().any(|x| x == v))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment {
    Glob(String),
    Group(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct PathPattern([Segment; 3]);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    include: PathPattern,
    excludes: Vec<PathPattern>,
}

fn parse_segment(raw: &str, whole: &str) -> Result<Segment, PatternError> {
    if raw.is_empty() {
        return Err(PatternError::EmptySegment(whole.to_string()));
    }
    if raw.starts_with('[') || raw.ends_with(']') {
        let inner = raw
            .strip_prefix('[')
            .and_then(|r| r.strip_suffix(']'))
            .filter(|n| !n.is_empty() && !n.contains(['[', ']', '*', '?', '!']))
            .ok_or_else(|| PatternError::BadGroup(whole.to_string()))?;
        return Ok(Segment::Group(inner.to_string()));
    }
    if let Some(c) = raw.chars().find(|c| matches!(c, '[' | ']' | '!')) {
        return Err(PatternError::IllegalChar(whole.to_string(), c));
    }
    Ok(Segment::Glob(raw.to_string()))
}

fn parse_path(raw: &str) -> Result<PathPattern, PatternError> {
    let parts: Vec<&str> = raw.split('/').collect();
    if parts.len() != 3 {
        return Err(PatternError::SegmentCount(raw.to_string()));
    }
    Ok(PathPattern([
        parse_segment(parts[0], raw)?,
        parse_segment(parts[1], raw)?,
        parse_segment(parts[2], raw)?,
    ]))
}

impl Pattern {
    pub fn parse(expr: &str) -> Result<Self, PatternError> {
        if expr.chars().count() > MAX_PATTERN_LEN {
            return Err(PatternError::TooLong);
        }
        let mut tokens = expr.split_whitespace();
        let first = tokens.next().ok_or(PatternError::Empty)?;
        if first.starts_with('!') {
            return Err(PatternError::StartsWithExclude);
        }
        let include = parse_path(first)?;
        let mut excludes = Vec::new();
        for t in tokens {
            let body = t
                .strip_prefix('!')
                .ok_or_else(|| PatternError::ExpectedExclude(t.to_string()))?;
            if excludes.len() == MAX_EXCLUDES {
                return Err(PatternError::TooManyExcludes);
            }
            excludes.push(parse_path(body)?);
        }
        Ok(Self { include, excludes })
    }

    pub fn matches_path(&self, path: &SensorPath, groups: &dyn NamedGroups) -> bool {
        self.include.matches(path, groups) && !self.excludes.iter().any(|e| e.matches(path, groups))
    }

    /// Descriptors matched by this pattern, in input order.
    pub fn select<'a>(
        &self,
        sensors: &'a [SensorDescriptor],
        groups: &dyn NamedGroups,
    ) -> Vec<&'a SensorDescriptor> {
        sensors
            .iter()
            .filter(|d| self.matches_path(&d.path, groups))
            .collect()
    }
}

/// Parse and match in one step.
pub fn match_sensors<'a>(
    expr: &str,
    sensors: &'a [SensorDescriptor],
    groups: &dyn NamedGroups,
) -> Result<Vec<&'a SensorDescriptor>, PatternError> {
    Ok(Pattern::parse(expr)?.select(sensors, groups))
}

impl PathPattern {
    fn matches(&self, path: &SensorPath, groups: &dyn NamedGroups) -> bool {
        let values = [
            path.category.as_str(),
            path.instance.as_str(),
            path.metric.as_str(),
        ];
        self.0.iter().zip(values).all(|(seg, v)| match seg {
            Segment::Glob(g) => glob_match(g, v),
            Segment::Group(n) => groups.contains(n, v).unwrap_or(false),
        })
    }
}

/// Iterative glob match with `*` and `?`, no recursion.
fn glob_match(pat: &str, text: &str) -> bool {
    let p: Vec<char> = pat.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < t.len() {
        if pi < p.len() && p[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some((sp, st)) = star {
            pi = sp + 1;
            ti = st + 1;
            star = Some((sp, st + 1));
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use compact_str::CompactString;

    fn d(c: &str, i: &str, m: &str) -> SensorDescriptor {
        SensorDescriptor {
            path: SensorPath {
                category: CompactString::from(c),
                instance: CompactString::from(i),
                metric: CompactString::from(m),
            },
            label: CompactString::from(format!("{c}/{i}/{m}")),
            unit: CompactString::from(""),
            default_max: 100,
            kind: crate::faces::ValueKind::Numeric,
        }
    }

    fn registry() -> Vec<SensorDescriptor> {
        vec![
            d("cpu", "total", "utilization"),
            d("cpu", "core_0", "utilization"),
            d("cpu", "core_1", "utilization"),
            d("cpu", "core_10", "utilization"),
            d("network", "en0", "rx_bps"),
            d("network", "en1", "rx_bps"),
            d("network", "lo0", "rx_bps"),
            d("network", "utun3", "rx_bps"),
            d("network", "total", "rx_bps"),
            d("network", "en0", "tx_bps"),
            d("disk", "disk0", "used_percent"),
            d("disk", "disk1", "used_percent"),
            d("thermal", "iwlwifi_1", "celsius"),
            d("thermal", "cpu_pkg", "celsius"),
        ]
    }

    fn groups() -> GroupTable {
        let mut g = GroupTable::default();
        g.0.insert("total".into(), vec!["total".into()]);
        g.0.insert("P".into(), vec!["core_0".into(), "core_1".into()]);
        g
    }

    fn paths(expr: &str) -> Vec<String> {
        let reg = registry();
        match_sensors(expr, &reg, &groups())
            .unwrap()
            .into_iter()
            .map(|d| format!("{}/{}/{}", d.path.category, d.path.instance, d.path.metric))
            .collect()
    }

    #[test]
    fn include_only() {
        assert_eq!(
            paths("cpu/core_*/utilization"),
            [
                "cpu/core_0/utilization",
                "cpu/core_1/utilization",
                "cpu/core_10/utilization"
            ]
        );
        assert_eq!(paths("disk/*/used_percent").len(), 2);
        assert_eq!(paths("cpu/total/utilization"), ["cpu/total/utilization"]);
        assert_eq!(paths("cpu/core_?/utilization").len(), 2);
    }

    #[test]
    fn exclude_named_group_total() {
        assert_eq!(
            paths("network/*/rx_bps !network/[total]/*"),
            [
                "network/en0/rx_bps",
                "network/en1/rx_bps",
                "network/lo0/rx_bps",
                "network/utun3/rx_bps"
            ]
        );
    }

    #[test]
    fn multiple_excludes() {
        assert_eq!(
            paths("network/*/rx_bps !network/lo*/* !network/utun*/* !network/[total]/*"),
            ["network/en0/rx_bps", "network/en1/rx_bps"]
        );
        assert_eq!(
            paths("thermal/*/celsius !thermal/iwlwifi*/*"),
            ["thermal/cpu_pkg/celsius"]
        );
    }

    #[test]
    fn exclude_wins_regardless_of_order_or_overlap() {
        // An exclude removes a match even when it sits next to a narrower include result.
        assert_eq!(
            paths("cpu/*/utilization !cpu/*/utilization"),
            Vec::<String>::new()
        );
        assert_eq!(
            paths("cpu/core_*/utilization !cpu/core_1*/utilization"),
            ["cpu/core_0/utilization"]
        );
        // Include cannot re-add: exclusions are only valid after the include.
        assert!(Pattern::parse("!network/lo0/* network/*/rx_bps").is_err());
    }

    #[test]
    fn named_group_include_and_unknown_group() {
        assert_eq!(
            paths("cpu/[P]/utilization"),
            ["cpu/core_0/utilization", "cpu/core_1/utilization"]
        );
        // Unknown group matches nothing, and does not error.
        assert!(paths("cpu/[E]/utilization").is_empty());
        let reg = registry();
        assert!(
            match_sensors("cpu/[P]/utilization", &reg, &NoGroups)
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn no_match_is_empty_not_error() {
        assert!(paths("gpu/*/utilization").is_empty());
        assert!(paths("cpu/nothere*/utilization").is_empty());
        assert!(match_sensors("cpu/*/*", &[], &NoGroups).unwrap().is_empty());
    }

    #[test]
    fn star_never_crosses_slash() {
        // `*` stays inside one segment: two segments cannot satisfy a three-segment path.
        assert!(Pattern::parse("network/*").is_err());
        assert!(Pattern::parse("network/*/*/*").is_err());
        assert!(glob_match("a*", "abc"));
        assert!(!glob_match("a*c", "abd"));
        assert!(glob_match("*", ""));
        assert!(glob_match("a*b*c", "aXXbYYc"));
        assert!(!glob_match("a?c", "ac"));
    }

    #[test]
    fn matching_is_case_sensitive_and_ordered() {
        assert!(paths("CPU/*/utilization").is_empty());
        let p = paths("network/*/*");
        assert_eq!(p[0], "network/en0/rx_bps");
    }

    #[test]
    fn malformed_patterns_return_errors() {
        use PatternError::*;
        assert_eq!(Pattern::parse(""), Err(Empty));
        assert_eq!(Pattern::parse("   "), Err(Empty));
        assert_eq!(Pattern::parse("!a/b/c"), Err(StartsWithExclude));
        assert!(matches!(Pattern::parse("a/b"), Err(SegmentCount(_))));
        assert!(matches!(Pattern::parse("a/b/c/d"), Err(SegmentCount(_))));
        assert!(matches!(Pattern::parse("a//c"), Err(EmptySegment(_))));
        assert!(matches!(
            Pattern::parse("a/b/c d/e/f"),
            Err(ExpectedExclude(_))
        ));
        assert!(matches!(Pattern::parse("a/b/c !"), Err(SegmentCount(_))));
        assert!(matches!(Pattern::parse("a/[/c"), Err(BadGroup(_))));
        assert!(matches!(Pattern::parse("a/[]/c"), Err(BadGroup(_))));
        assert!(matches!(Pattern::parse("a/x[P]/c"), Err(BadGroup(_))));
        assert!(matches!(Pattern::parse("a/[P]x/c"), Err(BadGroup(_))));
        assert!(matches!(Pattern::parse("a/b!/c"), Err(IllegalChar(_, '!'))));
        assert!(matches!(Pattern::parse("a/[a*]/c"), Err(BadGroup(_))));
    }

    #[test]
    fn limits_are_enforced() {
        let long = format!("a/{}/c", "x".repeat(MAX_PATTERN_LEN));
        assert_eq!(Pattern::parse(&long), Err(PatternError::TooLong));
        let many = format!("a/b/c{}", " !a/b/c".repeat(MAX_EXCLUDES + 1));
        assert_eq!(Pattern::parse(&many), Err(PatternError::TooManyExcludes));
        let ok = format!("a/b/c{}", " !a/b/c".repeat(MAX_EXCLUDES));
        assert!(Pattern::parse(&ok).is_ok());
    }

    #[test]
    fn extra_whitespace_is_tolerated() {
        assert_eq!(
            paths("  network/*/rx_bps \t !network/lo*/*  ").len(),
            4 /* en0 en1 utun3 total */
        );
    }
}
