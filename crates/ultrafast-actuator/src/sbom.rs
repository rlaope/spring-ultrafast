//! Packed Actuator SBOM resources, with the same default detection order as Boot.
use serde_json::{Value, json};
use std::collections::BTreeMap;
use ultrafast_webmvc::{Reply, web::MediaType};

#[derive(Clone, Default)]
pub struct Sboms(BTreeMap<&'static str, &'static [u8]>);

impl Sboms {
    pub fn from_resources(
        resources: impl IntoIterator<Item = (&'static str, &'static [u8])>,
    ) -> Self {
        let resources: BTreeMap<_, _> = resources.into_iter().collect();
        let mut sboms = BTreeMap::new();
        for (id, path) in [
            ("application", "META-INF/sbom/bom.json"),
            ("application", "META-INF/sbom/application.cdx.json"),
            ("native-image", "META-INF/native-image/sbom.json"),
        ] {
            if let Some(bytes) = resources.get(path) {
                sboms.entry(id).or_insert(*bytes);
            }
        }
        Self(sboms)
    }

    pub(super) fn ids(&self) -> Value {
        json!({"ids": self.0.keys().collect::<Vec<_>>()})
    }

    pub(super) fn document(&self, id: &str) -> Option<Reply> {
        let bytes = *self.0.get(id)?;
        let content = String::from_utf8_lossy(bytes);
        let compact: String = content
            .chars()
            .filter(|ch| !ch.is_ascii_whitespace())
            .collect();
        let media = if compact.contains("\"bomFormat\":\"CycloneDX\"") {
            "application/vnd.cyclonedx+json"
        } else if content.contains("\"spdxVersion\"") {
            "application/spdx+json"
        } else if content.contains("\"FoundBy\"") || content.contains("\"foundBy\"") {
            "application/vnd.syft+json"
        } else {
            "application/octet-stream"
        };
        Some(Reply::bytes(
            bytes,
            Some(MediaType::parse_media_type(media).expect("fixed MIME type")),
        ))
    }
}
