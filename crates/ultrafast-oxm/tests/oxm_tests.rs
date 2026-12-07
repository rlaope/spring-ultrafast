#![allow(non_snake_case)] // test names follow the Spring `Class__method` rule

//! Ports of spring-oxm tests (see compat/mapping/spring-oxm.toml). The Spring tests share a
//! `Flights`/`Flight` fixture with the namespace `http://samples.springframework.org/flight`.
//! quick-xml matches element names without their namespace prefix when reading, so the
//! prefixed fixture types rename for serialization only.

use serde::{Deserialize, Serialize};
use ultrafast_oxm::{Marshaller, QuickXmlMarshaller, Unmarshaller, XmlMappingError};

const EXPECTED_STRING: &str = "<tns:flights xmlns:tns=\"http://samples.springframework.org/flight\">\
<tns:flight><tns:number>42</tns:number></tns:flight></tns:flights>";

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename(serialize = "tns:flights", deserialize = "flights"))]
struct Flights {
    #[serde(rename = "@xmlns:tns", default)]
    ns: String,
    #[serde(rename(serialize = "tns:flight", deserialize = "flight"))]
    flight: Vec<FlightType>,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename(serialize = "tns:flight", deserialize = "flight"))]
struct FlightType {
    #[serde(rename(serialize = "tns:number", deserialize = "number"))]
    number: i64,
}

fn flights() -> Flights {
    Flights {
        ns: "http://samples.springframework.org/flight".into(),
        flight: vec![FlightType { number: 42 }],
    }
}

fn check_flights(f: &Flights) {
    assert_eq!(f.flight.len(), 1, "Invalid amount of flight elements");
    assert_eq!(f.flight[0].number, 42, "Number is invalid");
}

// ---- XStream fixture: <flight><flightNumber>42</flightNumber></flight>

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename = "flight")]
struct Flight {
    #[serde(rename = "flightNumber")]
    flight_number: i64,
}

const FLIGHT_XML: &str = "<flight><flightNumber>42</flightNumber></flight>";

// ================= AbstractMarshallerTests =================

#[test]
fn abstract_marshaller_tests__marshal_stream_result_writer() {
    let mut writer = String::new();
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&flights())
        .unwrap();
    writer.push_str(&xml);
    assert_eq!(writer, EXPECTED_STRING);
}

#[test]
fn abstract_marshaller_tests__marshal_stream_result_output_stream() {
    let mut os: Vec<u8> = Vec::new();
    QuickXmlMarshaller::new()
        .marshal(&flights(), &mut os)
        .unwrap();
    assert_eq!(String::from_utf8(os).unwrap(), EXPECTED_STRING);
}

// ================= AbstractUnmarshallerTests =================

#[test]
fn abstract_unmarshaller_tests__unmarshal_stream_source_reader() {
    let f: Flights = QuickXmlMarshaller::new()
        .unmarshal_str(EXPECTED_STRING)
        .unwrap();
    check_flights(&f);
}

#[test]
fn abstract_unmarshaller_tests__unmarshal_stream_source_input_stream() {
    let input = std::io::Cursor::new(EXPECTED_STRING.as_bytes().to_vec());
    let f: Flights = QuickXmlMarshaller::new().unmarshal(input).unwrap();
    check_flights(&f);
}

#[test]
fn abstract_unmarshaller_tests__unmarshal_partial_stax_source_xml_stream_reader() {
    // The inner `flight` element on its own, as the Stax reader positioned on it would yield.
    let fragment = "<tns:flight xmlns:tns=\"http://samples.springframework.org/flight\">\
<tns:number>42</tns:number></tns:flight>";
    let f: FlightType = QuickXmlMarshaller::new().unmarshal_str(fragment).unwrap();
    assert_eq!(f.number, 42, "Number is invalid");
}

// ================= Jaxb2MarshallerTests / Jaxb2UnmarshallerTests =================

#[test]
fn jaxb2_marshaller_tests__properties() {
    // JAXB_FORMATTED_OUTPUT
    let xml = QuickXmlMarshaller::new()
        .formatted_output(true)
        .marshal_to_string(&flights())
        .unwrap();
    assert!(
        xml.contains("\n  <tns:flight>\n    <tns:number>42</tns:number>"),
        "{xml}"
    );
    let back: Flights = QuickXmlMarshaller::new().unmarshal_str(&xml).unwrap();
    check_flights(&back);
}

#[test]
fn jaxb2_marshaller_tests__marshal_invalid_class() {
    let marshaller = QuickXmlMarshaller::new().bind::<FlightType>();
    let mut out = Vec::new();
    let err = marshaller.marshal(&flights(), &mut out).unwrap_err();
    assert!(matches!(err, XmlMappingError::Marshalling(_)), "{err}");
}

#[test]
fn jaxb2_marshaller_tests__supports_classes_to_be_bound() {
    let marshaller = QuickXmlMarshaller::new().bind::<Flights>();
    assert!(
        Marshaller::supports::<Flights>(&marshaller),
        "does not support Flights"
    );
    assert!(
        !Marshaller::supports::<FlightType>(&marshaller),
        "supports FlightType"
    );
    assert!(Unmarshaller::supports::<Flights>(&marshaller));
    assert!(!Unmarshaller::supports::<FlightType>(&marshaller));
}

#[derive(Serialize, Deserialize)]
struct DummyRootElement {
    t: DummyType,
}
#[derive(Serialize, Deserialize)]
struct DummyType {
    s: String,
}

#[test]
fn jaxb2_marshaller_tests__supports_xml_root_element() {
    let marshaller = QuickXmlMarshaller::new().bind::<DummyRootElement>();
    assert!(Marshaller::supports::<DummyRootElement>(&marshaller));
    assert!(!Marshaller::supports::<DummyType>(&marshaller));
}

#[derive(Serialize, Deserialize)]
#[serde(rename = "airplane")]
struct Airplane {
    name: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename = "brand-airplane")]
struct BrandAirplane {
    name: String,
}

#[test]
fn jaxb2_marshaller_tests__marshal_awrapped_object_holding_an_xml_element_decl_element() {
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&Airplane {
            name: "test".into(),
        })
        .unwrap();
    assert_eq!(xml, "<airplane><name>test</name></airplane>");
}

#[test]
fn jaxb2_marshaller_tests__unmarshal_stream_source_with_xml_options() {
    let doc =
        "<!DOCTYPE flight [<!ENTITY x \"y\">]><flight><flightNumber>42</flightNumber></flight>";
    // DTD support disabled (default)
    let err = QuickXmlMarshaller::new()
        .unmarshal_str::<Flight>(doc)
        .unwrap_err();
    assert!(matches!(err, XmlMappingError::Unmarshalling(_)));
    assert!(err.to_string().contains("disallow-doctype-decl"), "{err}");
    // DTD support enabled
    let f: Flight = QuickXmlMarshaller::new()
        .support_dtd(true)
        .unmarshal_str(doc)
        .unwrap();
    assert_eq!(f.flight_number, 42);
}

#[test]
fn jaxb2_unmarshaller_tests__unmarshal_file() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/jaxb2.xml");
    let file = std::fs::File::open(path).unwrap();
    let f: Flights = QuickXmlMarshaller::new().unmarshal(file).unwrap();
    check_flights(&f);
}

#[test]
fn jaxb2_unmarshaller_tests__unmarshal_partial_stax_source_xml_stream_reader() {
    let fragment = "<tns:flight xmlns:tns=\"http://samples.springframework.org/flight\">\
<tns:number>42</tns:number></tns:flight>";
    let f: FlightType = QuickXmlMarshaller::new().unmarshal_str(fragment).unwrap();
    assert_eq!(f.number, 42);
}

#[test]
fn jaxb2_unmarshaller_tests__unmarshal_an_xml_referring_to_awrapped_xml_element_decl() {
    let a: BrandAirplane = QuickXmlMarshaller::new()
        .unmarshal_str("<brand-airplane><name>test</name></brand-airplane>")
        .unwrap();
    assert_eq!(a.name, "test");
}

// ================= XStreamUnmarshallerTests =================

#[test]
fn xstream_unmarshaller_tests__unmarshal_stream_source_input_stream() {
    let f: Flight = QuickXmlMarshaller::new()
        .unmarshal(FLIGHT_XML.as_bytes())
        .unwrap();
    assert_eq!(f.flight_number, 42, "Number is invalid");
}

#[test]
fn xstream_unmarshaller_tests__unmarshal_stream_source_reader() {
    let f: Flight = QuickXmlMarshaller::new().unmarshal_str(FLIGHT_XML).unwrap();
    assert_eq!(f.flight_number, 42, "Number is invalid");
}

// ================= XStreamMarshallerTests =================

#[test]
fn xstream_marshaller_tests__marshal_stream_result_writer() {
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&Flight { flight_number: 42 })
        .unwrap();
    assert_eq!(xml, FLIGHT_XML);
}

#[test]
fn xstream_marshaller_tests__marshal_stream_result_output_stream() {
    let mut os = Vec::new();
    QuickXmlMarshaller::new()
        .marshal(&Flight { flight_number: 42 }, &mut os)
        .unwrap();
    assert_eq!(String::from_utf8(os).unwrap(), FLIGHT_XML);
}

#[derive(Serialize)]
#[serde(rename = "flight")]
struct AttrFlight {
    #[serde(rename = "@flightNumber")]
    flight_number: i64,
}

#[test]
fn xstream_marshaller_tests__use_attributes_for() {
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&AttrFlight { flight_number: 42 })
        .unwrap();
    assert_eq!(xml, "<flight flightNumber=\"42\"/>");
}

#[derive(Serialize)]
#[serde(rename = "flight")]
struct AliasedFlight {
    #[serde(rename = "flightNo")]
    flight_number: i64,
}

#[test]
fn xstream_marshaller_tests__field_aliases() {
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&AliasedFlight { flight_number: 42 })
        .unwrap();
    assert_eq!(xml, "<flight><flightNo>42</flightNo></flight>");
}

#[derive(Serialize)]
#[serde(rename = "flight")]
struct OmittedFlight {
    #[serde(skip_serializing)]
    #[allow(dead_code)]
    flight_number: i64,
}

#[test]
fn xstream_marshaller_tests__omit_fields() {
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&OmittedFlight { flight_number: 42 })
        .unwrap();
    assert!(!xml.contains("flightNumber"), "{xml}");
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
#[serde(rename = "flights")]
struct ImplicitFlights {
    #[serde(rename = "flight")]
    flights: Vec<Flight>,
    #[serde(rename = "string")]
    strings: Vec<String>,
}

#[test]
fn xstream_marshaller_tests__implicit_collections() {
    let value = ImplicitFlights {
        flights: vec![Flight { flight_number: 42 }],
        strings: vec!["42".into()],
    };
    let xml = QuickXmlMarshaller::new().marshal_to_string(&value).unwrap();
    assert!(!xml.contains("<flights><flights>"), "{xml}");
    assert!(xml.contains("<flight>"), "{xml}");
    assert!(!xml.contains("<strings>"), "{xml}");
    assert!(xml.contains("<string>42</string>"), "{xml}");
    let back: ImplicitFlights = QuickXmlMarshaller::new().unmarshal_str(&xml).unwrap();
    assert_eq!(back, value);
}

#[derive(Serialize)]
#[serde(rename = "flight")]
struct AnnotatedFlight {
    #[serde(rename = "number")]
    flight_number: i64,
}

#[test]
fn xstream_marshaller_tests__annotated_marshal_stream_result_writer() {
    let xml = QuickXmlMarshaller::new()
        .marshal_to_string(&AnnotatedFlight { flight_number: 42 })
        .unwrap();
    assert_eq!(xml, "<flight><number>42</number></flight>");
}
