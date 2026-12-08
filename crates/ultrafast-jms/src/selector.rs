//! A small subset of JMS message selectors: `name op literal [AND ...]` with `=`, `<>`, `<`,
//! `<=`, `>`, `>=`; string literals in single quotes, numbers and `TRUE`/`FALSE`.

use crate::message::{JmsMessage, JmsValue};

fn field(m: &JmsMessage, name: &str) -> Option<JmsValue> {
    match name {
        "JMSCorrelationID" => m.correlation_id.clone().map(JmsValue::Str),
        "JMSType" => m.jms_type.clone().map(JmsValue::Str),
        "JMSMessageID" => m.message_id.clone().map(JmsValue::Str),
        "JMSPriority" => Some(JmsValue::Int(m.priority)),
        "JMSDeliveryMode" => Some(JmsValue::Int(m.delivery_mode)),
        "JMSTimestamp" => Some(JmsValue::Long(m.timestamp)),
        _ => m.properties.get(name).cloned(),
    }
}

fn num(v: &JmsValue) -> Option<f64> {
    match v {
        JmsValue::Byte(v) => Some(*v as f64),
        JmsValue::Short(v) => Some(*v as f64),
        JmsValue::Int(v) => Some(*v as f64),
        JmsValue::Long(v) => Some(*v as f64),
        JmsValue::Float(v) => Some(*v as f64),
        JmsValue::Double(v) => Some(*v),
        _ => None,
    }
}

fn compare(v: &JmsValue, op: &str, lit: &str) -> bool {
    use std::cmp::Ordering;
    let ord: Option<Ordering> =
        if let Some(s) = lit.strip_prefix('\'').and_then(|l| l.strip_suffix('\'')) {
            match v {
                JmsValue::Str(x) => Some(x.as_str().cmp(s)),
                _ => None,
            }
        } else if lit.eq_ignore_ascii_case("true") || lit.eq_ignore_ascii_case("false") {
            match v {
                JmsValue::Bool(b) => Some(b.cmp(&lit.eq_ignore_ascii_case("true"))),
                _ => None,
            }
        } else {
            match (num(v), lit.parse::<f64>().ok()) {
                (Some(a), Some(b)) => a.partial_cmp(&b),
                _ => None,
            }
        };
    match (ord, op) {
        (Some(o), "=") => o == Ordering::Equal,
        (Some(o), "<>") => o != Ordering::Equal,
        (Some(o), "<") => o == Ordering::Less,
        (Some(o), "<=") => o != Ordering::Greater,
        (Some(o), ">") => o == Ordering::Greater,
        (Some(o), ">=") => o != Ordering::Less,
        _ => false,
    }
}

/// Whether `message` satisfies `selector`. An empty selector matches everything; a clause the
/// subset cannot parse does not match.
pub fn matches(selector: &str, message: &JmsMessage) -> bool {
    let selector = selector.trim();
    if selector.is_empty() {
        return true;
    }
    selector.split(" AND ").all(|clause| {
        let parts: Vec<&str> = clause.trim().splitn(3, char::is_whitespace).collect();
        if parts.len() != 3 {
            return false;
        }
        match field(message, parts[0]) {
            Some(v) => compare(&v, parts[1], parts[2].trim()),
            None => false,
        }
    })
}
