//! 带生效期的参数表（技术方案 4.3）。
//!
//! 每条参数有稳定的 `id`，每次修改保存为新版本（版本号加一），旧版本只读保留，
//! 以最新版本为准。生效区间是闭开区间 `[effective_from, effective_to)`，
//! `effective_to` 为 `None` 表示长期有效。只有「已生效」的参数参与计算。

use std::collections::BTreeMap;
use std::fmt;

use chrono::{NaiveDate, NaiveDateTime};
use rust_decimal::Decimal;

use crate::error::CoreError;

/// 参数的表名和键，如 `fba_fulfillment_fee` / `standard_1lb`。
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ParamKey {
    pub table: String,
    pub key: String,
}

impl ParamKey {
    pub fn new(table: impl Into<String>, key: impl Into<String>) -> Self {
        Self {
            table: table.into(),
            key: key.into(),
        }
    }
}

impl fmt::Display for ParamKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.table, self.key)
    }
}

/// 参数值：数值，或 JSON（重量段、尺寸分段、售价档等）。
#[derive(Debug, Clone, PartialEq)]
pub enum ParamValue {
    Number(Decimal),
    Json(serde_json::Value),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParamStatus {
    /// 草稿
    Draft,
    /// 待确认
    PendingConfirmation,
    /// 已生效：唯一参与计算的状态
    Active,
    /// 已作废
    Voided,
}

/// 参数来源：原件附件或链接、录入人、确认人、确认时间。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamSource {
    pub document: Option<String>,
    pub entered_by: String,
    pub confirmed_by: Option<String>,
    pub confirmed_at: Option<NaiveDateTime>,
}

/// 参数表中的一条参数的某个版本。
#[derive(Debug, Clone, PartialEq)]
pub struct ParamRecord {
    pub id: String,
    pub version: u32,
    pub key: ParamKey,
    pub value: ParamValue,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
    pub status: ParamStatus,
    pub source: ParamSource,
}

impl ParamRecord {
    /// 开始日含、结束日不含。
    pub fn covers(&self, date: NaiveDate) -> bool {
        self.effective_from <= date && self.effective_to.is_none_or(|to| date < to)
    }

    fn overlaps(&self, other: &Self) -> bool {
        let starts_before_other_ends = other.effective_to.is_none_or(|to| self.effective_from < to);
        let other_starts_before_self_ends =
            self.effective_to.is_none_or(|to| other.effective_from < to);
        starts_before_other_ends && other_starts_before_self_ends
    }

    pub fn reference(&self) -> ParamRef {
        ParamRef {
            id: self.id.clone(),
            version: self.version,
            key: self.key.clone(),
            effective_from: self.effective_from,
            effective_to: self.effective_to,
        }
    }
}

/// 计算明细里引用的参数：哪条参数的哪个版本。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParamRef {
    pub id: String,
    pub version: u32,
    pub key: ParamKey,
    pub effective_from: NaiveDate,
    pub effective_to: Option<NaiveDate>,
}

/// 每个参数 id 只保留最新版本。
fn latest_versions(records: &[ParamRecord]) -> BTreeMap<&str, &ParamRecord> {
    let mut latest: BTreeMap<&str, &ParamRecord> = BTreeMap::new();
    for record in records {
        let slot = latest.entry(record.id.as_str()).or_insert(record);
        if record.version > slot.version {
            *slot = record;
        }
    }
    latest
}

/// 保存前校验：区间合法、版本号连续、同一键的生效区间不与其他未作废参数重叠。
///
/// `existing` 是参数表里已有的全部版本，`candidate` 是要保存的新版本
/// （新参数版本为 1，修改已有参数为最新版本加一）。
pub fn validate_save(existing: &[ParamRecord], candidate: &ParamRecord) -> Result<(), CoreError> {
    if let Some(to) = candidate.effective_to {
        if to <= candidate.effective_from {
            return Err(CoreError::InvalidInterval {
                key: candidate.key.clone(),
                effective_from: candidate.effective_from,
                effective_to: to,
            });
        }
    }

    let latest = latest_versions(existing);
    let expected = match latest.get(candidate.id.as_str()) {
        Some(previous) => {
            if previous.key != candidate.key {
                return Err(CoreError::KeyChanged {
                    id: candidate.id.clone(),
                    from: previous.key.clone(),
                    to: candidate.key.clone(),
                });
            }
            previous.version + 1
        }
        None => 1,
    };
    if candidate.version != expected {
        return Err(CoreError::VersionConflict {
            key: candidate.key.clone(),
            id: candidate.id.clone(),
            expected,
            actual: candidate.version,
        });
    }

    if candidate.status == ParamStatus::Voided {
        return Ok(());
    }
    let conflict = latest.values().find(|other| {
        other.id != candidate.id
            && other.key == candidate.key
            && other.status != ParamStatus::Voided
            && other.overlaps(candidate)
    });
    match conflict {
        Some(other) => Err(CoreError::OverlappingInterval {
            key: candidate.key.clone(),
            existing: Box::new(other.reference()),
        }),
        None => Ok(()),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Resolution {
    Found(Box<ParamRecord>),
    /// 多条已生效参数同时覆盖计算日期（例如同步进来的数据未经保存校验），不静默挑一条。
    Conflicting(Vec<ParamRef>),
    Expired(NaiveDate),
    NotYetEffective(NaiveDate),
}

impl Resolution {
    /// 同一键有多条已生效参数时：覆盖计算日期的优先，其次报最近结束的，再次报最早开始的。
    fn preferred_over(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Conflicting(_), _) => true,
            (_, Self::Conflicting(_)) => false,
            (Self::Found(_), _) => true,
            (_, Self::Found(_)) => false,
            (Self::Expired(a), Self::Expired(b)) => a >= b,
            (Self::Expired(_), Self::NotYetEffective(_)) => true,
            (Self::NotYetEffective(_), Self::Expired(_)) => false,
            (Self::NotYetEffective(a), Self::NotYetEffective(b)) => a <= b,
        }
    }
}

/// 某个日期的参数快照：每个键在该日期生效的那一条「已生效」参数。
#[derive(Debug, Clone, PartialEq)]
pub struct ParamSnapshot {
    as_of: NaiveDate,
    entries: BTreeMap<ParamKey, Resolution>,
}

impl ParamSnapshot {
    /// 按计划发货日期或计算日期，从参数表的全部版本中取出快照。
    pub fn resolve(records: &[ParamRecord], as_of: NaiveDate) -> Self {
        let mut entries: BTreeMap<ParamKey, Resolution> = BTreeMap::new();
        let active = latest_versions(records)
            .into_values()
            .filter(|record| record.status == ParamStatus::Active);
        for record in active {
            let candidate = if record.covers(as_of) {
                Resolution::Found(Box::new(record.clone()))
            } else if record.effective_from > as_of {
                Resolution::NotYetEffective(record.effective_from)
            } else {
                // 未覆盖且已开始，说明结束日不晚于计算日期。
                Resolution::Expired(record.effective_to.unwrap_or(as_of))
            };
            if let (Some(Resolution::Found(current)), Resolution::Found(_)) =
                (entries.get(&record.key), &candidate)
            {
                let refs = vec![current.reference(), record.reference()];
                entries.insert(record.key.clone(), Resolution::Conflicting(refs));
                continue;
            }
            if let (Some(Resolution::Conflicting(refs)), true) =
                (entries.get_mut(&record.key), record.covers(as_of))
            {
                refs.push(record.reference());
                continue;
            }
            let keep_current = entries
                .get(&record.key)
                .is_some_and(|current| current.preferred_over(&candidate));
            if !keep_current {
                entries.insert(record.key.clone(), candidate);
            }
        }
        Self { as_of, entries }
    }

    pub fn as_of(&self) -> NaiveDate {
        self.as_of
    }

    /// 取参数；缺失、过期或尚未生效都返回明确错误。
    pub fn get(&self, key: &ParamKey) -> Result<&ParamRecord, CoreError> {
        match self.entries.get(key) {
            Some(Resolution::Found(record)) => Ok(record),
            Some(Resolution::Conflicting(refs)) => Err(CoreError::ConflictingParams {
                key: key.clone(),
                as_of: self.as_of,
                conflicting: refs.clone(),
            }),
            Some(Resolution::Expired(ended)) => Err(CoreError::ExpiredParam {
                key: key.clone(),
                as_of: self.as_of,
                ended: *ended,
            }),
            Some(Resolution::NotYetEffective(starts)) => Err(CoreError::NotYetEffective {
                key: key.clone(),
                as_of: self.as_of,
                starts: *starts,
            }),
            None => Err(CoreError::MissingParam {
                key: key.clone(),
                as_of: self.as_of,
            }),
        }
    }

    /// 取数值参数，并返回它的引用以便写进计算明细。
    pub fn number(&self, key: &ParamKey) -> Result<(Decimal, ParamRef), CoreError> {
        let record = self.get(key)?;
        match &record.value {
            ParamValue::Number(value) => Ok((*value, record.reference())),
            ParamValue::Json(_) => Err(CoreError::InvalidParamValue {
                key: key.clone(),
                reason: "需要数值，实际为 JSON".into(),
            }),
        }
    }

    /// 取 JSON 参数，并返回它的引用以便写进计算明细。
    pub fn json(&self, key: &ParamKey) -> Result<(&serde_json::Value, ParamRef), CoreError> {
        let record = self.get(key)?;
        match &record.value {
            ParamValue::Json(value) => Ok((value, record.reference())),
            ParamValue::Number(_) => Err(CoreError::InvalidParamValue {
                key: key.clone(),
                reason: "需要 JSON，实际为数值".into(),
            }),
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    pub(crate) fn record(
        id: &str,
        version: u32,
        key: &str,
        value: &str,
        from: &str,
        to: Option<&str>,
        status: ParamStatus,
    ) -> ParamRecord {
        ParamRecord {
            id: id.into(),
            version,
            key: ParamKey::new("test_table", key),
            value: ParamValue::Number(value.parse().unwrap()),
            effective_from: date(from),
            effective_to: to.map(date),
            status,
            source: ParamSource {
                document: Some("https://example.com/fee".into()),
                entered_by: "录入人".into(),
                confirmed_by: None,
                confirmed_at: None,
            },
        }
    }

    fn key(k: &str) -> ParamKey {
        ParamKey::new("test_table", k)
    }

    use ParamStatus::*;

    #[test]
    fn interval_includes_start_and_excludes_end() {
        let r = record("a", 1, "k", "1", "2026-01-15", Some("2026-02-01"), Active);
        assert!(!r.covers(date("2026-01-14")));
        assert!(r.covers(date("2026-01-15")));
        assert!(r.covers(date("2026-01-31")));
        assert!(!r.covers(date("2026-02-01")));
    }

    #[test]
    fn rejects_empty_or_reversed_interval() {
        let r = record("a", 1, "k", "1", "2026-02-01", Some("2026-02-01"), Draft);
        assert!(matches!(
            validate_save(&[], &r),
            Err(CoreError::InvalidInterval { .. })
        ));
    }

    #[test]
    fn rejects_overlap_on_same_key() {
        let existing = vec![record(
            "a",
            1,
            "k",
            "1",
            "2026-01-01",
            Some("2026-07-01"),
            Active,
        )];
        let overlapping = record("b", 1, "k", "2", "2026-06-30", None, Draft);
        assert_eq!(
            validate_save(&existing, &overlapping),
            Err(CoreError::OverlappingInterval {
                key: key("k"),
                existing: Box::new(existing[0].reference()),
            })
        );
        let open_ended = vec![record("a", 1, "k", "1", "2026-01-01", None, Active)];
        let later = record("b", 1, "k", "2", "2030-01-01", None, Draft);
        assert!(validate_save(&open_ended, &later).is_err());
    }

    #[test]
    fn adjacent_intervals_other_keys_and_voided_do_not_conflict() {
        let existing = vec![
            record("a", 1, "k", "1", "2026-01-01", Some("2026-07-01"), Active),
            record("v", 1, "k", "9", "2026-07-01", None, Voided),
        ];
        let adjacent = record("b", 1, "k", "2", "2026-07-01", None, Draft);
        assert_eq!(validate_save(&existing, &adjacent), Ok(()));
        let other_key = record("c", 1, "other", "2", "2026-03-01", None, Active);
        assert_eq!(validate_save(&existing, &other_key), Ok(()));
        let voiding_new = record("d", 1, "k", "3", "2026-03-01", None, Voided);
        assert_eq!(validate_save(&existing, &voiding_new), Ok(()));
    }

    #[test]
    fn new_version_replaces_old_interval() {
        let existing = vec![
            record("a", 1, "k", "1", "2026-01-01", None, Active),
            record("a", 2, "k", "1", "2026-01-01", Some("2027-01-15"), Active),
        ];
        // 旧版本 1 长期有效，但最新版本 2 已在 2027-01-15 结束，新参数可以接上。
        let next = record("b", 1, "k", "2", "2027-01-15", None, Draft);
        assert_eq!(validate_save(&existing, &next), Ok(()));
        // 修改自身不与自己的旧版本冲突。
        let edit = record("a", 3, "k", "1.5", "2026-01-01", Some("2027-01-15"), Active);
        assert_eq!(validate_save(&existing, &edit), Ok(()));
    }

    #[test]
    fn version_must_follow_latest() {
        let existing = vec![record("a", 1, "k", "1", "2026-01-01", None, Draft)];
        let stale = record("a", 1, "k", "2", "2026-01-01", None, Active);
        assert!(matches!(
            validate_save(&existing, &stale),
            Err(CoreError::VersionConflict {
                expected: 2,
                actual: 1,
                ..
            })
        ));
        let fresh = record("b", 2, "k2", "2", "2026-01-01", None, Draft);
        assert!(matches!(
            validate_save(&existing, &fresh),
            Err(CoreError::VersionConflict {
                expected: 1,
                actual: 2,
                ..
            })
        ));
        let moved = record("a", 2, "k2", "2", "2026-01-01", None, Draft);
        assert!(matches!(
            validate_save(&existing, &moved),
            Err(CoreError::KeyChanged { .. })
        ));
    }

    #[test]
    fn snapshot_uses_only_active_latest_version() {
        let records = vec![
            record("a", 1, "k", "1", "2026-01-01", None, Active),
            record("a", 2, "k", "2", "2026-01-01", None, Active),
            record("d", 1, "draft", "3", "2026-01-01", None, Draft),
            record(
                "p",
                1,
                "pending",
                "3",
                "2026-01-01",
                None,
                PendingConfirmation,
            ),
            record("v", 1, "voided", "3", "2026-01-01", None, Voided),
            record("x", 1, "superseded", "3", "2026-01-01", None, Active),
            record("x", 2, "superseded", "3", "2026-01-01", None, Voided),
        ];
        let snapshot = ParamSnapshot::resolve(&records, date("2026-06-01"));
        let (value, reference) = snapshot.number(&key("k")).unwrap();
        assert_eq!(value, "2".parse().unwrap());
        assert_eq!(reference.version, 2);
        for missing in ["draft", "pending", "voided", "superseded", "absent"] {
            assert!(matches!(
                snapshot.get(&key(missing)),
                Err(CoreError::MissingParam { .. })
            ));
        }
    }

    #[test]
    fn snapshot_picks_period_by_date_and_reports_expired() {
        let records = vec![
            record("old", 1, "k", "1", "2026-01-01", Some("2026-07-01"), Active),
            record("new", 1, "k", "2", "2026-07-01", Some("2027-01-01"), Active),
        ];
        let on = |d: &str| ParamSnapshot::resolve(&records, date(d));
        assert_eq!(on("2026-06-30").number(&key("k")).unwrap().1.id, "old");
        assert_eq!(on("2026-07-01").number(&key("k")).unwrap().1.id, "new");
        assert_eq!(
            on("2027-01-01").get(&key("k")),
            Err(CoreError::ExpiredParam {
                key: key("k"),
                as_of: date("2027-01-01"),
                ended: date("2027-01-01"),
            })
        );
        assert_eq!(
            on("2025-12-31").get(&key("k")),
            Err(CoreError::NotYetEffective {
                key: key("k"),
                as_of: date("2025-12-31"),
                starts: date("2026-01-01"),
            })
        );
    }

    #[test]
    fn snapshot_rejects_overlapping_active_params() {
        // 绕过 validate_save 的数据（如同步进来）不静默挑一条。
        let records = vec![
            record("a", 1, "k", "1", "2026-01-01", None, Active),
            record("b", 1, "k", "2", "2026-06-01", None, Active),
            record("c", 1, "k", "3", "2026-03-01", Some("2026-07-01"), Active),
        ];
        match ParamSnapshot::resolve(&records, date("2026-06-15")).get(&key("k")) {
            Err(CoreError::ConflictingParams { conflicting, .. }) => {
                let ids: Vec<_> = conflicting.iter().map(|r| r.id.as_str()).collect();
                assert_eq!(ids, ["a", "b", "c"]);
            }
            other => panic!("应报冲突，实际 {other:?}"),
        }
        let before = ParamSnapshot::resolve(&records, date("2026-02-01"));
        assert_eq!(before.number(&key("k")).unwrap().1.id, "a");
    }

    #[test]
    fn number_rejects_json_value() {
        let mut r = record("a", 1, "k", "1", "2026-01-01", None, Active);
        r.value = ParamValue::Json(serde_json::json!([{ "max_lb": 1, "fee": 3.22 }]));
        let snapshot = ParamSnapshot::resolve(&[r], date("2026-01-01"));
        assert!(snapshot.get(&key("k")).is_ok());
        assert!(matches!(
            snapshot.number(&key("k")),
            Err(CoreError::InvalidParamValue { .. })
        ));
    }
}
