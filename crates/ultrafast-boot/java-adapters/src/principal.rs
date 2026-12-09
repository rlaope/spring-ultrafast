//! Metadata-selected support for Spring MVC's authentication principal resolver.
use ultrafast_translate::runtime::{
    AnnotationSite, AnnotationValue, AppMetadata, Heap, JavaResult, ParameterMetadata,
};

pub(super) const ANNOTATION: &str =
    "org.springframework.security.core.annotation.AuthenticationPrincipal";

#[derive(Clone, Copy)]
pub(super) struct Argument {
    expected: &'static str,
    error_on_invalid_type: bool,
}

impl Argument {
    pub fn plan(
        metadata: &AppMetadata,
        parameter: &ParameterMetadata,
        site: &AnnotationSite,
        security: bool,
    ) -> Result<Self, String> {
        let error = |message| super::servlet::at(site, message);
        if !security || parameter.annotations.len() != 1 {
            return Err(error(
                "@AuthenticationPrincipal requires one mounted security resolver and no other binding annotation",
            ));
        }
        let mut error_on_invalid_type = false;
        for (name, value) in site.arguments {
            match (*name, value) {
                ("expression", AnnotationValue::Constant("STRING", "")) => (),
                (
                    "errorOnInvalidType",
                    AnnotationValue::Constant("BOOLEAN", value @ ("true" | "false")),
                ) => {
                    error_on_invalid_type = *value == "true";
                }
                _ => {
                    return Err(error("@AuthenticationPrincipal expression or option"));
                }
            }
        }
        let Some(class) = parameter
            .descriptor
            .strip_prefix('L')
            .and_then(|value| value.strip_suffix(';'))
        else {
            return Err(error(
                "translated @AuthenticationPrincipal requires a reference type",
            ));
        };
        let binary = class.replace('/', ".");
        // Every translated principal has class metadata; allow common external
        // Java reference types with their stable JVM names as well.
        let expected = metadata
            .classes
            .iter()
            .find(|ty| ty.binary_name == binary)
            .map(|ty| ty.name)
            .or(match binary.as_str() {
                "java.lang.String" => Some("java.lang.String"),
                "java.lang.Object" => Some("java.lang.Object"),
                _ => None,
            })
            .ok_or_else(|| {
                error("translated @AuthenticationPrincipal target is not an attributed class")
            })?;
        Ok(Self {
            expected,
            error_on_invalid_type,
        })
    }

    pub fn resolve(self, heap: &mut Heap) -> JavaResult {
        ultrafast_security_host::authentication::principal_argument(
            heap,
            self.expected,
            self.error_on_invalid_type,
        )
    }
}
