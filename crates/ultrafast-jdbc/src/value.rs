//! SQL values: binding parameters and reading columns without reflection.
//!
//! Spring binds `Object` arguments with `setObject` and converts result columns with
//! `getObject` + a `ConversionService`. Here [`SqlValue`] is the dynamic value; [`FromSql`]
//! converts a column (or a `SqlValue`) into a Rust type with Spring-like leniency
//! (`int8` into `i32` with a range check, numbers into `String`, ...).

use std::fmt;

use chrono::{DateTime, NaiveDate, NaiveDateTime, NaiveTime, Utc};
use sqlx::encode::IsNull;
use sqlx::error::BoxDynError;
use sqlx::postgres::types::Oid;
use sqlx::postgres::{PgArgumentBuffer, PgRow, PgTypeInfo, PgValueRef};
use sqlx::{Column, Decode, Encode, Postgres, Row, Type, TypeInfo, ValueRef};
use ultrafast_tx::DataAccessError;

/// A dynamically typed SQL value. Spring: the `Object` passed to `setObject` / returned by
/// `getObject`.
#[derive(Clone, Debug, PartialEq)]
pub enum SqlValue {
    /// SQL `NULL` (bound with an unspecified type, so PostgreSQL infers it).
    Null,
    /// `boolean`.
    Bool(bool),
    /// `smallint`.
    I16(i16),
    /// `integer`.
    I32(i32),
    /// `bigint`.
    I64(i64),
    /// `real`.
    F32(f32),
    /// `double precision`.
    F64(f64),
    /// `text` / `varchar`.
    Text(String),
    /// `bytea`.
    Bytes(Vec<u8>),
    /// `jsonb`.
    Json(serde_json::Value),
    /// `timestamp`.
    Timestamp(NaiveDateTime),
    /// `timestamptz`.
    TimestampTz(DateTime<Utc>),
    /// `date`.
    Date(NaiveDate),
    /// `time`.
    Time(NaiveTime),
}

impl SqlValue {
    /// Whether this is SQL `NULL`.
    pub fn is_null(&self) -> bool {
        matches!(self, SqlValue::Null)
    }

    /// The value as `i64` if it is an integer.
    pub fn as_i64(&self) -> Option<i64> {
        match self {
            SqlValue::I16(v) => Some(*v as i64),
            SqlValue::I32(v) => Some(*v as i64),
            SqlValue::I64(v) => Some(*v),
            _ => None,
        }
    }

    /// Reads column `idx` of `row` (Spring: `JdbcUtils.getResultSetValue`).
    pub fn from_column(row: &PgRow, idx: usize) -> Result<SqlValue, DataAccessError> {
        let raw = row
            .try_get_raw(idx)
            .map_err(|e| DataAccessError::InvalidResultSetAccess(e.to_string()))?;
        if raw.is_null() {
            return Ok(SqlValue::Null);
        }
        let type_name = raw.type_info().name().to_string();
        fn dec<'r, T: Decode<'r, Postgres>>(v: PgValueRef<'r>) -> Result<T, DataAccessError> {
            T::decode(v).map_err(|e| DataAccessError::TypeMismatch(e.to_string()))
        }
        Ok(match type_name.as_str() {
            "BOOL" => SqlValue::Bool(dec(raw)?),
            "INT2" => SqlValue::I16(dec(raw)?),
            "INT4" => SqlValue::I32(dec(raw)?),
            "INT8" => SqlValue::I64(dec(raw)?),
            "OID" => SqlValue::I64(dec::<Oid>(raw)?.0 as i64),
            "FLOAT4" => SqlValue::F32(dec(raw)?),
            "FLOAT8" => SqlValue::F64(dec(raw)?),
            "TEXT" | "VARCHAR" | "BPCHAR" | "NAME" | "CHAR" | "CITEXT" | "UNKNOWN" => {
                SqlValue::Text(dec(raw)?)
            }
            "BYTEA" => SqlValue::Bytes(dec(raw)?),
            "JSON" | "JSONB" => SqlValue::Json(dec::<sqlx::types::Json<serde_json::Value>>(raw)?.0),
            "TIMESTAMP" => SqlValue::Timestamp(dec(raw)?),
            "TIMESTAMPTZ" => SqlValue::TimestampTz(dec(raw)?),
            "DATE" => SqlValue::Date(dec(raw)?),
            "TIME" => SqlValue::Time(dec(raw)?),
            "VOID" => SqlValue::Null,
            other => {
                let col = row.columns().get(idx).map(|c| c.name()).unwrap_or("?");
                return Err(DataAccessError::TypeMismatch(format!(
                    "Unsupported column type {other} for column '{col}': cast it in SQL \
                     (e.g. ::text or ::float8)"
                )));
            }
        })
    }

    fn pg_type(&self) -> PgTypeInfo {
        match self {
            SqlValue::Null => PgTypeInfo::with_oid(Oid(0)),
            SqlValue::Bool(_) => <bool as Type<Postgres>>::type_info(),
            SqlValue::I16(_) => <i16 as Type<Postgres>>::type_info(),
            SqlValue::I32(_) => <i32 as Type<Postgres>>::type_info(),
            SqlValue::I64(_) => <i64 as Type<Postgres>>::type_info(),
            SqlValue::F32(_) => <f32 as Type<Postgres>>::type_info(),
            SqlValue::F64(_) => <f64 as Type<Postgres>>::type_info(),
            SqlValue::Text(_) => <String as Type<Postgres>>::type_info(),
            SqlValue::Bytes(_) => <Vec<u8> as Type<Postgres>>::type_info(),
            SqlValue::Json(_) => {
                <sqlx::types::Json<serde_json::Value> as Type<Postgres>>::type_info()
            }
            SqlValue::Timestamp(_) => <NaiveDateTime as Type<Postgres>>::type_info(),
            SqlValue::TimestampTz(_) => <DateTime<Utc> as Type<Postgres>>::type_info(),
            SqlValue::Date(_) => <NaiveDate as Type<Postgres>>::type_info(),
            SqlValue::Time(_) => <NaiveTime as Type<Postgres>>::type_info(),
        }
    }
}

impl fmt::Display for SqlValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SqlValue::Null => f.write_str("null"),
            SqlValue::Bool(v) => write!(f, "{v}"),
            SqlValue::I16(v) => write!(f, "{v}"),
            SqlValue::I32(v) => write!(f, "{v}"),
            SqlValue::I64(v) => write!(f, "{v}"),
            SqlValue::F32(v) => write!(f, "{v}"),
            SqlValue::F64(v) => write!(f, "{v}"),
            SqlValue::Text(v) => f.write_str(v),
            SqlValue::Bytes(v) => write!(f, "{v:?}"),
            SqlValue::Json(v) => write!(f, "{v}"),
            SqlValue::Timestamp(v) => write!(f, "{v}"),
            SqlValue::TimestampTz(v) => write!(f, "{v}"),
            SqlValue::Date(v) => write!(f, "{v}"),
            SqlValue::Time(v) => write!(f, "{v}"),
        }
    }
}

impl Type<Postgres> for SqlValue {
    fn type_info() -> PgTypeInfo {
        PgTypeInfo::with_oid(Oid(0))
    }
    fn compatible(_ty: &PgTypeInfo) -> bool {
        true
    }
}

impl<'q> Encode<'q, Postgres> for SqlValue {
    fn encode_by_ref(&self, buf: &mut PgArgumentBuffer) -> Result<IsNull, BoxDynError> {
        match self {
            SqlValue::Null => Ok(IsNull::Yes),
            SqlValue::Bool(v) => <bool as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::I16(v) => <i16 as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::I32(v) => <i32 as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::I64(v) => <i64 as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::F32(v) => <f32 as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::F64(v) => <f64 as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::Text(v) => <String as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::Bytes(v) => <Vec<u8> as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::Json(v) => {
                <sqlx::types::Json<&serde_json::Value> as Encode<Postgres>>::encode_by_ref(
                    &sqlx::types::Json(v),
                    buf,
                )
            }
            SqlValue::Timestamp(v) => <NaiveDateTime as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::TimestampTz(v) => <DateTime<Utc> as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::Date(v) => <NaiveDate as Encode<Postgres>>::encode_by_ref(v, buf),
            SqlValue::Time(v) => <NaiveTime as Encode<Postgres>>::encode_by_ref(v, buf),
        }
    }

    fn produces(&self) -> Option<PgTypeInfo> {
        Some(self.pg_type())
    }
}

macro_rules! from_value {
    ($($t:ty => $v:ident),* $(,)?) => {$(
        impl From<$t> for SqlValue {
            fn from(x: $t) -> Self { SqlValue::$v(x.into()) }
        }
    )*};
}
from_value!(
    bool => Bool, i16 => I16, i32 => I32, i64 => I64, f32 => F32, f64 => F64,
    String => Text, &str => Text, Vec<u8> => Bytes, serde_json::Value => Json,
    NaiveDateTime => Timestamp, DateTime<Utc> => TimestampTz, NaiveDate => Date,
    NaiveTime => Time, u8 => I16, u16 => I32, i8 => I16,
);

impl From<&String> for SqlValue {
    fn from(x: &String) -> Self {
        SqlValue::Text(x.clone())
    }
}

impl From<u32> for SqlValue {
    fn from(x: u32) -> Self {
        SqlValue::I64(x as i64)
    }
}

impl<T: Into<SqlValue>> From<Option<T>> for SqlValue {
    fn from(x: Option<T>) -> Self {
        x.map_or(SqlValue::Null, Into::into)
    }
}

/// Builds a `Vec<SqlValue>` argument list: `args![1, "x", None::<i32>]`.
#[macro_export]
macro_rules! args {
    () => { ::std::vec::Vec::<$crate::SqlValue>::new() };
    ($($v:expr),+ $(,)?) => { ::std::vec![$($crate::SqlValue::from($v)),+] };
}

/// Conversion from a SQL value to a Rust type (Spring: `getObject(col, requiredType)` plus
/// the `ConversionService`).
pub trait FromSql: Sized {
    /// Converts `v`; `NULL` is an error unless `Self` is an `Option`.
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError>;

    #[doc(hidden)]
    fn from_mysql_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        Self::from_sql(v)
    }
}

fn mismatch(v: &SqlValue, target: &str) -> DataAccessError {
    DataAccessError::TypeMismatch(format!(
        "Type mismatch: cannot convert value [{v}] ({v:?}) to required type [{target}]"
    ))
}

fn null(target: &str) -> DataAccessError {
    DataAccessError::TypeMismatch(format!("Null value for required type [{target}]"))
}

macro_rules! from_sql_int {
    ($($t:ty),*) => {$(
        impl FromSql for $t {
            fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
                let n: i64 = match &v {
                    SqlValue::Null => return Err(null(stringify!($t))),
                    SqlValue::I16(_) | SqlValue::I32(_) | SqlValue::I64(_) => v.as_i64().unwrap(),
                    SqlValue::Text(s) => s.trim().parse::<i64>().map_err(|_| mismatch(&v, stringify!($t)))?,
                    SqlValue::Bool(b) => *b as i64,
                    _ => return Err(mismatch(&v, stringify!($t))),
                };
                <$t>::try_from(n).map_err(|_| mismatch(&v, stringify!($t)))
            }
        }
    )*};
}
from_sql_int!(i8, i16, i32, i64, u8, u16, u32, u64, usize);

macro_rules! from_sql_float {
    ($($t:ty),*) => {$(
        impl FromSql for $t {
            fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
                match &v {
                    SqlValue::Null => Err(null(stringify!($t))),
                    SqlValue::F32(x) => Ok(*x as $t),
                    SqlValue::F64(x) => Ok(*x as $t),
                    SqlValue::I16(_) | SqlValue::I32(_) | SqlValue::I64(_) => Ok(v.as_i64().unwrap() as $t),
                    SqlValue::Text(s) => s.trim().parse::<$t>().map_err(|_| mismatch(&v, stringify!($t))),
                    _ => Err(mismatch(&v, stringify!($t))),
                }
            }
        }
    )*};
}
from_sql_float!(f32, f64);

impl FromSql for bool {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match &v {
            SqlValue::Bool(b) => Ok(*b),
            SqlValue::I16(_) | SqlValue::I32(_) | SqlValue::I64(_) => Ok(v.as_i64() != Some(0)),
            SqlValue::Null => Err(null("bool")),
            _ => Err(mismatch(&v, "bool")),
        }
    }
}

impl FromSql for String {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match v {
            SqlValue::Null => Err(null("String")),
            SqlValue::Text(s) => Ok(s),
            SqlValue::Bytes(_) => Err(mismatch(&v, "String")),
            other => Ok(other.to_string()),
        }
    }

    fn from_mysql_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        // SQLx cannot distinguish a binary-collated VARCHAR from VARBINARY in
        // the public type metadata. Decode only an explicit typed text request;
        // untyped and byte reads must keep the original bytes.
        match v {
            SqlValue::Bytes(bytes) => String::from_utf8(bytes).map_err(|_| {
                DataAccessError::TypeMismatch("MySQL value is not valid UTF-8 for String".into())
            }),
            other => Self::from_sql(other),
        }
    }
}

impl FromSql for Vec<u8> {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match v {
            SqlValue::Bytes(b) => Ok(b),
            SqlValue::Text(s) => Ok(s.into_bytes()),
            SqlValue::Null => Err(null("Vec<u8>")),
            other => Err(mismatch(&other, "Vec<u8>")),
        }
    }
}

impl FromSql for serde_json::Value {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match v {
            SqlValue::Json(j) => Ok(j),
            SqlValue::Text(s) => {
                serde_json::from_str(&s).map_err(|e| DataAccessError::TypeMismatch(e.to_string()))
            }
            SqlValue::Null => Ok(serde_json::Value::Null),
            other => Err(mismatch(&other, "serde_json::Value")),
        }
    }
}

macro_rules! from_sql_exact {
    ($($t:ty => $v:ident),*) => {$(
        impl FromSql for $t {
            fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
                match v {
                    SqlValue::$v(x) => Ok(x),
                    SqlValue::Null => Err(null(stringify!($t))),
                    other => Err(mismatch(&other, stringify!($t))),
                }
            }
        }
    )*};
}
from_sql_exact!(NaiveDate => Date, NaiveTime => Time, DateTime<Utc> => TimestampTz);

impl FromSql for NaiveDateTime {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match v {
            SqlValue::Timestamp(x) => Ok(x),
            SqlValue::TimestampTz(x) => Ok(x.naive_utc()),
            SqlValue::Date(d) => Ok(d.and_time(NaiveTime::MIN)),
            SqlValue::Null => Err(null("NaiveDateTime")),
            other => Err(mismatch(&other, "NaiveDateTime")),
        }
    }
}

impl FromSql for SqlValue {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        Ok(v)
    }
}

impl<T: FromSql> FromSql for Option<T> {
    fn from_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match v {
            SqlValue::Null => Ok(None),
            other => T::from_sql(other).map(Some),
        }
    }

    fn from_mysql_sql(v: SqlValue) -> Result<Self, DataAccessError> {
        match v {
            SqlValue::Null => Ok(None),
            other => T::from_mysql_sql(other).map(Some),
        }
    }
}
