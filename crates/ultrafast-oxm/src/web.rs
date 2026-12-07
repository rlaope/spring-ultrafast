//! `application/xml` codec for `ultrafast-web`.

use ultrafast_web::MediaType;
use ultrafast_web::codec::{BodyKind, CodecError, DeserializeSink, HttpMessageCodec};

use crate::QuickXmlMarshaller;

/// XML bodies via [`QuickXmlMarshaller`]. Spring:
/// `org.springframework.http.converter.xml.MappingJackson2XmlHttpMessageConverter` /
/// `Jaxb2RootElementHttpMessageConverter` (`application/xml`, `text/xml`, `application/*+xml`).
///
/// Register it with `HttpMessageCodecs` or as a bean providing `dyn HttpMessageCodec`.
#[derive(Clone, Debug, Default)]
pub struct XmlCodec {
    marshaller: QuickXmlMarshaller,
}

impl XmlCodec {
    /// A codec with the default marshaller (no declaration, compact output, DTD rejected).
    pub fn new() -> Self {
        Self::default()
    }

    /// A codec that uses a configured marshaller (root name, indentation, DTD switch...).
    /// Bound types are not consulted; the codec only sees type-erased values.
    pub fn with_marshaller(marshaller: QuickXmlMarshaller) -> Self {
        Self { marshaller }
    }
}

impl HttpMessageCodec for XmlCodec {
    fn supported_media_types(&self) -> Vec<MediaType> {
        vec![
            MediaType::application_xml(),
            MediaType::text_xml(),
            MediaType::new("application", "*+xml").expect("valid media type"),
        ]
    }

    fn reads(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Object
    }

    fn writes(&self, kind: BodyKind) -> bool {
        kind == BodyKind::Object
    }

    fn write(
        &self,
        value: &dyn erased_serde::Serialize,
        _media: &MediaType,
    ) -> Result<Vec<u8>, CodecError> {
        self.marshaller
            .write_unchecked(&value)
            .map(String::into_bytes)
            .map_err(|e| CodecError::NotWritable(e.to_string()))
    }

    fn read(
        &self,
        body: &[u8],
        _content_type: Option<&MediaType>,
        sink: &mut DeserializeSink<'_>,
    ) -> Result<(), CodecError> {
        let text = self
            .marshaller
            .checked_text(body)
            .map_err(|e| CodecError::NotReadable(e.to_string()))?;
        let mut de = quick_xml::de::Deserializer::from_str(text);
        sink(&mut <dyn erased_serde::Deserializer>::erase(&mut de))
            .map_err(|e| CodecError::NotReadable(format!("XML parse error: {e}")))
    }
}
