//! The `application/xml` codec for ultrafast-web and unmarshalling hardening. These are our
//! own tests (Spring has no counterpart), so they are not in the compat ledger.
#![cfg(feature = "web")]

use serde::{Deserialize, Serialize};
use ultrafast_oxm::web::XmlCodec;
use ultrafast_oxm::{QuickXmlMarshaller, Unmarshaller, XmlMappingError};
use ultrafast_web::MediaType;
use ultrafast_web::codec::{BodyKind, HttpMessageCodec, read_value, write_value};

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "flight")]
struct Flight {
    number: i64,
}

#[test]
fn codec_round_trip_and_media_types() {
    let codec = XmlCodec::new();
    assert!(codec.can_read(BodyKind::Object, Some(&MediaType::application_xml())));
    assert!(codec.can_write(BodyKind::Object, Some(&MediaType::text_xml())));
    assert!(!codec.can_write(BodyKind::Object, Some(&MediaType::application_json())));
    assert!(!codec.can_read(BodyKind::Text, None));
    let bytes = write_value(&codec, &Flight { number: 7 }, &MediaType::application_xml()).unwrap();
    assert_eq!(bytes, b"<flight><number>7</number></flight>");
    let back: Flight = read_value(&codec, &bytes, None).unwrap();
    assert_eq!(back, Flight { number: 7 });
}

#[test]
fn codec_rejects_malformed_doctype_and_wrong_shape() {
    let codec = XmlCodec::new();
    for body in [
        &b"<flight><number>x</number></flight>"[..],
        b"<flight>",
        b"\xff\xfe",
        b"<!DOCTYPE flight [<!ENTITY a SYSTEM \"file:///etc/passwd\">]><flight><number>1</number></flight>",
    ] {
        assert!(read_value::<Flight>(&codec, body, None).is_err());
    }
}

#[test]
fn deep_nesting_is_rejected_not_overflowed() {
    let body = "<a>".repeat(100_000);
    let err = QuickXmlMarshaller::new()
        .unmarshal_str::<Flight>(&body)
        .unwrap_err();
    assert!(matches!(err, XmlMappingError::Unmarshalling(_)));
}

#[test]
fn root_name_and_declaration_for_maps() {
    let m = QuickXmlMarshaller::new()
        .root("flights")
        .xml_declaration(true);
    let mut map = std::collections::BTreeMap::new();
    map.insert("a", 1);
    let xml = ultrafast_oxm::Marshaller::marshal_to_string(&m, &map).unwrap();
    assert_eq!(
        xml,
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><flights><a>1</a></flights>"
    );
}
