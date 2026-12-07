/// Spring: `org.springframework.oxm.XmlMappingException` and its subclasses.
#[derive(Debug, thiserror::Error)]
pub enum XmlMappingError {
    /// Spring: `MarshallingFailureException`.
    #[error("MarshallingFailureException: {0}")]
    Marshalling(String),
    /// Spring: `UnmarshallingFailureException`.
    #[error("UnmarshallingFailureException: {0}")]
    Unmarshalling(String),
    /// Spring: `ValidationFailureException`.
    #[error("ValidationFailureException: {0}")]
    Validation(String),
    /// Spring: `UncategorizedMappingException`.
    #[error("UncategorizedMappingException: {0}")]
    Uncategorized(String),
}
