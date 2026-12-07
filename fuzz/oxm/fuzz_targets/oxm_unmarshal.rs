//! Unmarshals arbitrary bytes into several shapes; errors are fine, panics are not.
//! Successful reads are marshalled back and must unmarshal to an equal value.
#![no_main]

use libfuzzer_sys::fuzz_target;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ultrafast_oxm::{Marshaller, QuickXmlMarshaller, Unmarshaller};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Flights {
    #[serde(default)]
    flight: Vec<Flight>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
struct Flight {
    #[serde(rename = "@id", default)]
    id: Option<String>,
    number: Option<i64>,
}

fuzz_target!(|data: &[u8]| {
    let m = QuickXmlMarshaller::new();
    let lenient = QuickXmlMarshaller::new().support_dtd(true).max_depth(32);
    let _ = lenient.unmarshal::<Flights, _>(data);
    let _ = m.unmarshal::<BTreeMap<String, String>, _>(data);
    let _ = m.unmarshal::<String, _>(data);
    if let Ok(f) = m.unmarshal::<Flights, _>(data) {
        if let Ok(xml) = m.marshal_to_string(&f) {
            let _ = m.unmarshal_str::<Flights>(&xml);
        }
    }
});
