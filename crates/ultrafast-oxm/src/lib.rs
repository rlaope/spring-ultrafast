//! Replaces Spring Framework's `spring-oxm` module.
//!
//! Object/XML mapping: the [`Marshaller`]/[`Unmarshaller`] abstraction, implemented with
//! `quick-xml` and serde derives ([`QuickXmlMarshaller`]).
//!
//! Spring's `Jaxb2Marshaller` and `XStreamMarshaller` configure the mapping through
//! annotations and setters (`setAliases`, `setUseAttributeFor`, ...). Here the mapping is the
//! serde derive on the type: `#[serde(rename = "flight")]` for names, `#[serde(rename =
//! "@number")]` for attributes. The marshaller only carries what serde cannot: the root element
//! name, indentation, the XML declaration, the DTD switch and the set of bound types.
//!
//! With the `web` feature, [`web::XmlCodec`] plugs the marshaller into `ultrafast-web` as an
//! `application/xml` message codec.

mod error;
mod marshaller;

pub use error::XmlMappingError;
pub use marshaller::QuickXmlMarshaller;

use std::io::{Read, Write};

use serde::Serialize;
use serde::de::DeserializeOwned;

#[cfg(feature = "web")]
pub mod web;

/// Writes Rust values as XML. Spring: `org.springframework.oxm.Marshaller`.
pub trait Marshaller {
    /// Whether values of type `T` can be marshalled. Spring: `Marshaller#supports(Class)`.
    fn supports<T: ?Sized + 'static>(&self) -> bool;

    /// Writes `value` as XML to `out`. Spring: `Marshaller#marshal(Object, Result)` with a
    /// `StreamResult`. Fails with [`XmlMappingError::Marshalling`] when the type is not
    /// supported or serialization fails.
    fn marshal<T, W>(&self, value: &T, out: W) -> Result<(), XmlMappingError>
    where
        T: Serialize + ?Sized + 'static,
        W: Write;

    /// Marshals into a `String`.
    fn marshal_to_string<T>(&self, value: &T) -> Result<String, XmlMappingError>
    where
        T: Serialize + ?Sized + 'static,
    {
        let mut buf = Vec::new();
        self.marshal(value, &mut buf)?;
        String::from_utf8(buf).map_err(|e| XmlMappingError::Marshalling(e.to_string()))
    }
}

/// Reads XML into Rust values. Spring: `org.springframework.oxm.Unmarshaller`.
pub trait Unmarshaller {
    /// Whether XML can be read into `T`. Spring: `Unmarshaller#supports(Class)`.
    fn supports<T: ?Sized + 'static>(&self) -> bool;

    /// Reads one `T` from `source`. Spring: `Unmarshaller#unmarshal(Source)` with a
    /// `StreamSource`. Fails with [`XmlMappingError::Unmarshalling`] on malformed XML, a
    /// rejected DOCTYPE or a document that does not fit `T`.
    fn unmarshal<T, R>(&self, source: R) -> Result<T, XmlMappingError>
    where
        T: DeserializeOwned + 'static,
        R: Read;

    /// Unmarshals from a string.
    fn unmarshal_str<T>(&self, xml: &str) -> Result<T, XmlMappingError>
    where
        T: DeserializeOwned + 'static,
    {
        self.unmarshal(xml.as_bytes())
    }
}
