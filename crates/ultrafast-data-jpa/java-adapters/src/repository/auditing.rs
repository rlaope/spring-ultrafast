//! Spring Data JPA's default Instant date auditing on the repository heap.
use super::{
    AnnotationValue, AppMetadata, Backend, ClassMetadata, FieldMetadata, Heap, JavaResult,
    MemberId, Origin, SqlValue, Value, at, database_error, site, source, store,
};
use chrono::{DateTime, NaiveDateTime, SubsecRound, TimeDelta, Utc};
use std::{collections::BTreeSet, time::SystemTime};
use ultrafast_jdk::time::{instant_of_epoch_second, instant_text, instant_type};

const ENABLE: &str = "org.springframework.data.jpa.repository.config.EnableJpaAuditing";
const LISTENERS: &str = "jakarta.persistence.EntityListeners";
const LISTENER: &str = "org.springframework.data.jpa.domain.support.AuditingEntityListener";
const CONFIGURATION: &str = "org.springframework.context.annotation.Configuration";
const CREATED: &str = "org.springframework.data.annotation.CreatedDate";
const MODIFIED: &str = "org.springframework.data.annotation.LastModifiedDate";
pub(super) const INSTANT: &str = "Ljava/time/Instant;";

pub fn listener_type(heap: &mut Heap) {
    heap.set_parents(LISTENER, &["java.lang.Object"]);
}

pub(super) fn enable(
    metadata: &AppMetadata,
    primary: &ClassMetadata,
    consumed: &mut BTreeSet<(&'static str, &'static str)>,
) -> Result<bool, String> {
    let package = primary.name.rsplit_once('.').map(|(package, _)| package);
    let mut enabled = false;
    for class in metadata
        .classes
        .iter()
        .filter(|c| matches!(c.origin, Origin::Source { .. }))
    {
        let Some(tag) = site(class.annotations, ENABLE) else {
            continue;
        };
        let scanned = package.is_none_or(|package| {
            class
                .name
                .strip_prefix(package)
                .is_some_and(|tail| tail.starts_with('.'))
        });
        if enabled
            || !scanned
            || (class.name != primary.name && site(class.annotations, CONFIGURATION).is_none())
        {
            return Err(at(
                source(tag),
                "translated JPA auditing requires one direct scanned configuration",
            ));
        }
        for (key, value) in tag.arguments {
            if !matches!(
                (*key, value),
                (
                    "auditorAwareRef" | "dateTimeProviderRef",
                    AnnotationValue::Constant("STRING", "")
                ) | (
                    "modifyOnCreate" | "setDates",
                    AnnotationValue::Constant("BOOLEAN", "true")
                )
            ) {
                return Err(at(
                    source(tag),
                    &format!("unsupported @EnableJpaAuditing option {key}"),
                ));
            }
        }
        enabled = true;
        consumed.insert((tag.target, tag.name));
    }
    Ok(enabled)
}

#[derive(Clone, Default)]
pub(super) struct Dates {
    enabled: bool,
    created: Option<MemberId<'static>>,
    modified: Option<MemberId<'static>>,
}

impl Dates {
    pub(super) fn plan(
        class: &ClassMetadata,
        enabled: bool,
        identity: bool,
        consumed: &mut BTreeSet<(&'static str, &'static str)>,
    ) -> Result<Self, String> {
        let mut dates = Self::default();
        let listener = site(class.annotations, LISTENERS);
        if let Some(tag) = listener {
            if !matches!(
                tag.arguments,
                [("value", AnnotationValue::Class(LISTENER))]
                    | [(
                        "value",
                        AnnotationValue::Array([AnnotationValue::Class(LISTENER)])
                    )]
            ) || !identity
            {
                return Err(at(
                    source(tag),
                    "translated @EntityListeners requires the sole AuditingEntityListener and an IDENTITY id",
                ));
            }
            consumed.insert((tag.target, tag.name));
            dates.enabled = enabled;
        }
        for field in class.fields {
            for (name, slot) in [
                (CREATED, &mut dates.created),
                (MODIFIED, &mut dates.modified),
            ] {
                if let Some(tag) = site(field.annotations, name) {
                    if listener.is_none()
                        || !tag.arguments.is_empty()
                        || !date_field(field)
                        || slot.replace(field.id).is_some()
                    {
                        return Err(at(
                            source(tag),
                            "translated auditing requires one writable Instant field per date annotation and AuditingEntityListener",
                        ));
                    }
                    consumed.insert((tag.target, tag.name));
                }
            }
        }
        Ok(dates)
    }

    pub(super) fn active(&self) -> bool {
        self.enabled && (self.created.is_some() || self.modified.is_some())
    }

    pub(super) fn touch(&self, heap: &mut Heap, entity: Value, new: bool) -> JavaResult<()> {
        if !self.active() {
            return Ok(());
        }
        let now = DateTime::<Utc>::from(SystemTime::now());
        // Hibernate leaves the H2-bound managed Instant untouched; a reload
        // sees the column's storage precision. Preserve the PostgreSQL path.
        let now = if matches!(store(heap)?.pool, Backend::H2(_)) {
            now
        } else {
            now.trunc_subsecs(6)
        };
        let instant = read(heap, now)?;
        if new && let Some(created) = self.created {
            heap.app_write_field(created, Some(entity), instant)?;
        }
        if let Some(modified) = self.modified {
            heap.app_write_field(modified, Some(entity), instant)?;
        }
        Ok(())
    }
}

pub(super) fn is_date(field: &FieldMetadata) -> bool {
    [CREATED, MODIFIED]
        .iter()
        .any(|name| site(field.annotations, name).is_some())
}

fn date_field(field: &FieldMetadata) -> bool {
    field.id.descriptor == INSTANT
        && field.modifiers & (0x0008 | 0x0010 | 0x0080) == 0
        && site(field.annotations, "jakarta.persistence.Transient").is_none()
        && site(field.annotations, "jakarta.persistence.Embedded").is_none()
}

pub(super) fn read(heap: &mut Heap, instant: DateTime<Utc>) -> JavaResult {
    instant_type(heap);
    instant_of_epoch_second(
        heap,
        &[
            Value::Long(instant.timestamp()),
            Value::Long(i64::from(instant.timestamp_subsec_nanos())),
        ],
    )
}

pub(super) fn timestamp(value: SqlValue) -> Result<SqlValue, String> {
    Ok(match value {
        SqlValue::Timestamp(instant) => SqlValue::TimestampTz(instant.and_utc()),
        SqlValue::Text(text) => {
            let instant = DateTime::parse_from_rfc3339(&text)
                .map(|dt| dt.to_utc())
                .or_else(|_| {
                    NaiveDateTime::parse_from_str(&text, "%Y-%m-%d %H:%M:%S%.f")
                        .map(|dt| dt.and_utc())
                })
                .map_err(|error| error.to_string())?;
            SqlValue::TimestampTz(instant)
        }
        SqlValue::Null | SqlValue::TimestampTz(_) => value,
        _ => return Err("expected a timestamp for a translated Instant".into()),
    })
}

pub(super) fn bind(heap: &mut Heap, value: Value) -> JavaResult<SqlValue> {
    let text = instant_text(heap, value, &[])?;
    let text = heap
        .string_units(text)
        .ok_or_else(|| "Instant.toString did not return String".to_owned())
        .and_then(|units| String::from_utf16(units).map_err(|error| error.to_string()))
        .map_err(|error| database_error(heap, error))?;
    let value = timestamp(SqlValue::Text(text)).map_err(|error| database_error(heap, error))?;
    if let SqlValue::TimestampTz(instant) = value
        && matches!(store(heap)?.pool, Backend::H2(_))
    {
        // The H2 SQL-init subset accepts unqualified TIMESTAMP (scale 6).
        // Round half-up before binding to SQLite and use the same value for
        // dirty comparison, without modifying the managed Instant.
        let nanos = instant.timestamp_subsec_nanos();
        let rounded = ((nanos + 500) / 1_000) * 1_000;
        return instant
            .checked_add_signed(TimeDelta::nanoseconds(
                i64::from(rounded) - i64::from(nanos),
            ))
            .map(SqlValue::TimestampTz)
            .ok_or_else(|| database_error(heap, "H2 timestamp out of range after rounding"));
    }
    Ok(value)
}

// Compare bound entity fields with their database representation, ignoring only
// storage differences (e.g. SQLite's integer width or date-as-text encoding).
pub(super) fn column_eq(old: &SqlValue, new: &SqlValue) -> bool {
    match (old, new) {
        (SqlValue::Text(old), SqlValue::Date(new)) => old
            .parse::<chrono::NaiveDate>()
            .is_ok_and(|date| date == *new),
        (old, new) if old.as_i64().is_some() => old.as_i64() == new.as_i64(),
        (old, new) => old == new,
    }
}
