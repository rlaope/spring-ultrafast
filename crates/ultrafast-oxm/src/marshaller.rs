use std::any::TypeId;
use std::collections::HashSet;
use std::io::{Read, Write};

use quick_xml::events::Event;
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Marshaller, Unmarshaller, XmlMappingError};

/// Marshals and unmarshals with serde derives over `quick-xml`.
///
/// Spring: `org.springframework.oxm.jaxb.Jaxb2Marshaller` (`classesToBeBound` becomes
/// [`bind`](Self::bind), `JAXB_FORMATTED_OUTPUT` becomes [`formatted_output`](Self::formatted_output),
/// `supportDtd` stays [`support_dtd`](Self::support_dtd)).
///
/// Unmarshalling rejects a `<!DOCTYPE>` unless [`support_dtd`](Self::support_dtd) is set, and
/// rejects elements nested deeper than [`max_depth`](Self::max_depth). External entities are
/// never resolved.
#[derive(Clone, Debug)]
pub struct QuickXmlMarshaller {
    bound: HashSet<TypeId>,
    root: Option<String>,
    indent: Option<(char, usize)>,
    declaration: bool,
    support_dtd: bool,
    max_depth: usize,
}

impl Default for QuickXmlMarshaller {
    fn default() -> Self {
        Self {
            bound: HashSet::new(),
            root: None,
            indent: None,
            declaration: false,
            support_dtd: false,
            max_depth: 256,
        }
    }
}

impl QuickXmlMarshaller {
    /// A marshaller that supports every serde type. Spring: `new Jaxb2Marshaller()`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Restricts the marshaller to the bound types (call once per type). Spring:
    /// `setClassesToBeBound`. With no bound type every type is supported.
    pub fn bind<T: ?Sized + 'static>(mut self) -> Self {
        self.bound.insert(TypeId::of::<T>());
        self
    }

    /// Root element name for values that do not name themselves (maps, sequences) or to
    /// override the struct name. Spring: `@XmlRootElement(name = ...)` / `XStream` alias.
    pub fn root(mut self, name: impl Into<String>) -> Self {
        self.root = Some(name.into());
        self
    }

    /// Pretty-prints marshalled output with two spaces. Spring: `JAXB_FORMATTED_OUTPUT`.
    pub fn formatted_output(mut self, enabled: bool) -> Self {
        self.indent = enabled.then_some((' ', 2));
        self
    }

    /// Writes `<?xml version="1.0" encoding="UTF-8"?>` first. Spring: `JAXB_FRAGMENT` unset.
    pub fn xml_declaration(mut self, enabled: bool) -> Self {
        self.declaration = enabled;
        self
    }

    /// Accepts a `<!DOCTYPE>` when unmarshalling (default: rejected). Spring:
    /// `Jaxb2Marshaller#setSupportDtd`.
    pub fn support_dtd(mut self, enabled: bool) -> Self {
        self.support_dtd = enabled;
        self
    }

    /// Maximum element nesting accepted when unmarshalling (default 256).
    pub fn max_depth(mut self, depth: usize) -> Self {
        self.max_depth = depth;
        self
    }

    fn is_supported<T: ?Sized + 'static>(&self) -> bool {
        self.bound.is_empty() || self.bound.contains(&TypeId::of::<T>())
    }

    /// Writes `value` without the bound-type check (used by the web codec, which only has a
    /// type-erased value).
    pub(crate) fn write_unchecked<T: Serialize + ?Sized>(
        &self,
        value: &T,
    ) -> Result<String, XmlMappingError> {
        let mut out = String::new();
        if self.declaration {
            out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>");
            if self.indent.is_some() {
                out.push('\n');
            }
        }
        let fail = |e: quick_xml::SeError| XmlMappingError::Marshalling(e.to_string());
        match &self.root {
            Some(root) => {
                let mut ser =
                    quick_xml::se::Serializer::with_root(&mut out, Some(root)).map_err(fail)?;
                if let Some((c, n)) = self.indent {
                    ser.indent(c, n);
                }
                value.serialize(ser).map_err(fail)?;
            }
            None => {
                let mut ser = quick_xml::se::Serializer::new(&mut out);
                if let Some((c, n)) = self.indent {
                    ser.indent(c, n);
                }
                value.serialize(ser).map_err(fail)?;
            }
        }
        Ok(out)
    }

    /// Checks DOCTYPE and nesting depth, then returns the text.
    pub(crate) fn checked_text<'a>(&self, bytes: &'a [u8]) -> Result<&'a str, XmlMappingError> {
        let text = std::str::from_utf8(bytes)
            .map_err(|e| XmlMappingError::Unmarshalling(format!("invalid UTF-8: {e}")))?;
        let mut reader = quick_xml::Reader::from_str(text);
        let mut depth = 0usize;
        loop {
            match reader.read_event() {
                Ok(Event::Eof) => break,
                Ok(Event::DocType(_)) if !self.support_dtd => {
                    return Err(XmlMappingError::Unmarshalling(
                        "DOCTYPE is disallowed when the feature \
                         \"http://apache.org/xml/features/disallow-doctype-decl\" is true"
                            .into(),
                    ));
                }
                Ok(Event::Start(_)) => {
                    depth += 1;
                    if depth > self.max_depth {
                        return Err(XmlMappingError::Unmarshalling(format!(
                            "element nesting exceeds {}",
                            self.max_depth
                        )));
                    }
                }
                Ok(Event::End(_)) => depth = depth.saturating_sub(1),
                Ok(_) => {}
                Err(e) => return Err(XmlMappingError::Unmarshalling(e.to_string())),
            }
        }
        Ok(text)
    }

    /// Deserializes already checked text.
    pub(crate) fn read_checked<T: DeserializeOwned>(
        &self,
        text: &str,
    ) -> Result<T, XmlMappingError> {
        quick_xml::de::from_str(text).map_err(|e| XmlMappingError::Unmarshalling(e.to_string()))
    }
}

impl Marshaller for QuickXmlMarshaller {
    fn supports<T: ?Sized + 'static>(&self) -> bool {
        self.is_supported::<T>()
    }

    fn marshal<T, W>(&self, value: &T, mut out: W) -> Result<(), XmlMappingError>
    where
        T: Serialize + ?Sized + 'static,
        W: Write,
    {
        if !self.is_supported::<T>() {
            return Err(XmlMappingError::Marshalling(format!(
                "type {} is not bound to this marshaller",
                std::any::type_name::<T>()
            )));
        }
        let xml = self.write_unchecked(value)?;
        out.write_all(xml.as_bytes())
            .map_err(|e| XmlMappingError::Marshalling(e.to_string()))
    }
}

impl Unmarshaller for QuickXmlMarshaller {
    fn supports<T: ?Sized + 'static>(&self) -> bool {
        self.is_supported::<T>()
    }

    fn unmarshal<T, R>(&self, mut source: R) -> Result<T, XmlMappingError>
    where
        T: DeserializeOwned + 'static,
        R: Read,
    {
        if !self.is_supported::<T>() {
            return Err(XmlMappingError::Unmarshalling(format!(
                "type {} is not bound to this marshaller",
                std::any::type_name::<T>()
            )));
        }
        let mut bytes = Vec::new();
        source
            .read_to_end(&mut bytes)
            .map_err(|e| XmlMappingError::Unmarshalling(e.to_string()))?;
        let text = self.checked_text(&bytes)?;
        self.read_checked(text)
    }
}
