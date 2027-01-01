//! Version vectors: one counter per device, written as `"A-92"` or `"A-92,B-7"`.
//!
//! Every edit on a device bumps that device's counter. An entity records the
//! version that last changed it (`entityVersion`, one element) and, in diffs,
//! the knowledge its author had (`madeWithKnowledge`, a full vector).

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
#[error("invalid version: {0:?}")]
pub struct VersionError(pub String);

/// One device's counter, e.g. `A-92`.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct VersionStamp {
    pub device: String,
    pub counter: u64,
}

impl FromStr for VersionStamp {
    type Err = VersionError;
    fn from_str(s: &str) -> Result<Self, VersionError> {
        let s = s.trim();
        let (device, counter) = s.rsplit_once('-').ok_or_else(|| VersionError(s.into()))?;
        let counter = counter.parse().map_err(|_| VersionError(s.into()))?;
        if device.is_empty() {
            return Err(VersionError(s.into()));
        }
        Ok(VersionStamp {
            device: device.to_string(),
            counter,
        })
    }
}

impl fmt::Display for VersionStamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}-{}", self.device, self.counter)
    }
}

/// A set of per-device counters. Missing devices count as 0.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VersionVector(BTreeMap<String, u64>);

impl VersionVector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, device: &str) -> u64 {
        self.0.get(device).copied().unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.0.values().all(|&c| c == 0)
    }

    /// True if this vector has seen the given stamp.
    pub fn contains(&self, stamp: &VersionStamp) -> bool {
        self.get(&stamp.device) >= stamp.counter
    }

    /// True if every counter here is at least the other's.
    pub fn dominates(&self, other: &VersionVector) -> bool {
        other.0.iter().all(|(d, &c)| self.get(d) >= c)
    }

    pub fn strictly_dominates(&self, other: &VersionVector) -> bool {
        self.dominates(other) && self != other
    }

    /// Raises this vector to include a stamp.
    pub fn observe(&mut self, stamp: &VersionStamp) {
        let e = self.0.entry(stamp.device.clone()).or_insert(0);
        *e = (*e).max(stamp.counter);
    }

    /// Pointwise maximum.
    pub fn merge(&mut self, other: &VersionVector) {
        for (d, &c) in &other.0 {
            let e = self.0.entry(d.clone()).or_insert(0);
            *e = (*e).max(c);
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, u64)> {
        self.0.iter().map(|(d, &c)| (d.as_str(), c))
    }
}

impl FromStr for VersionVector {
    type Err = VersionError;
    fn from_str(s: &str) -> Result<Self, VersionError> {
        let mut v = VersionVector::new();
        for part in s.split(',').map(str::trim).filter(|p| !p.is_empty()) {
            v.observe(&part.parse()?);
        }
        Ok(v)
    }
}

impl fmt::Display for VersionVector {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut first = true;
        for (d, c) in &self.0 {
            if !first {
                f.write_str(",")?;
            }
            write!(f, "{d}-{c}")?;
            first = false;
        }
        Ok(())
    }
}

macro_rules! string_serde {
    ($t:ty) => {
        impl Serialize for $t {
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
                s.collect_str(self)
            }
        }
        impl<'de> Deserialize<'de> for $t {
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                let s = String::deserialize(d)?;
                s.parse().map_err(serde::de::Error::custom)
            }
        }
    };
}
string_serde!(VersionStamp);
string_serde!(VersionVector);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_display() {
        let v: VersionVector = "A-92,B-7".parse().unwrap();
        assert_eq!(v.get("A"), 92);
        assert_eq!(v.get("C"), 0);
        assert_eq!(v.to_string(), "A-92,B-7");
        let s: VersionStamp = "AB-3".parse().unwrap();
        assert_eq!(s.device, "AB");
        assert!("A92".parse::<VersionStamp>().is_err());
    }

    #[test]
    fn dominance() {
        let a: VersionVector = "A-5,B-2".parse().unwrap();
        let b: VersionVector = "A-4,B-2".parse().unwrap();
        let c: VersionVector = "A-3,B-3".parse().unwrap();
        assert!(a.dominates(&b) && a.strictly_dominates(&b));
        assert!(!a.dominates(&c) && !c.dominates(&a));
        let mut m = a.clone();
        m.merge(&c);
        assert_eq!(m.to_string(), "A-5,B-3");
        assert!(a.contains(&"B-2".parse().unwrap()));
    }
}
