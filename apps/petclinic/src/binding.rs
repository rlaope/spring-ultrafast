//! Form binding and validation. Spring: `WebDataBinder` (`setAllowedFields`, type conversion
//! with `typeMismatch` errors), `BindingResult` / `Errors` (`rejectValue`), Bean Validation on
//! `@Valid` arguments (Hibernate Validator messages) and the PetClinic's `PetValidator`.
//!
//! Field errors keep Spring's message resolution: a code from `messages.properties`
//! (`typeMismatch.birthDate`, `duplicate`, ...), else the default message.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use serde_json::{Map, Value, json};

use crate::i18n;
use crate::model::{Owner, Pet, PetType, Visit};
use crate::web::{WebRequest, html_escape};

/// One field error. Spring: `FieldError` (code + default message + rejected value).
#[derive(Clone, Debug, PartialEq)]
pub struct FieldError {
    /// The message code (`required`, `typeMismatch.birthDate`, `NotBlank`, ...).
    pub code: String,
    /// The resolved message.
    pub message: String,
}

/// Spring: `BindingResult` for one model attribute: field errors in the order they were
/// registered, plus the raw values to show again in the form (`th:field`).
#[derive(Clone, Debug, Default)]
pub struct BindingResult {
    errors: Vec<(String, FieldError)>,
    raw: BTreeMap<String, String>,
}

impl BindingResult {
    /// Spring: `hasErrors`.
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// Spring: `hasFieldErrors(field)`.
    pub fn has_field_errors(&self, field: &str) -> bool {
        self.errors.iter().any(|(f, _)| f == field)
    }

    /// Spring: `rejectValue(field, code, defaultMessage)` with the message resolved from the
    /// PetClinic bundle when the code is there.
    pub fn reject_value(&mut self, field: &str, code: &str, default_message: &str, lang: &str) {
        let message = i18n::message(code, lang).unwrap_or_else(|| default_message.to_string());
        self.errors.push((
            field.to_string(),
            FieldError {
                code: code.to_string(),
                message,
            },
        ));
    }

    /// Records a Bean Validation violation (`NotBlank`, `Size`, `Pattern`).
    fn violation(&mut self, field: &str, code: &str, message: String) {
        self.errors.push((
            field.to_string(),
            FieldError {
                code: code.to_string(),
                message,
            },
        ));
    }

    /// The submitted (unconverted) value of a field, if it was bound.
    pub fn raw_value(&self, field: &str) -> Option<&str> {
        self.raw.get(field).map(String::as_str)
    }

    /// Spring: `getAllErrors` messages, in order.
    pub fn all_messages(&self) -> Vec<String> {
        self.errors.iter().map(|(_, e)| e.message.clone()).collect()
    }

    /// The `errors` part of the form model: field -> messages.
    pub fn errors_model(&self) -> Value {
        let mut m = Map::new();
        for (f, e) in &self.errors {
            let entry = m.entry(f.clone()).or_insert_with(|| Value::Array(vec![]));
            if let Value::Array(a) = entry {
                a.push(Value::String(e.message.clone()));
            }
        }
        Value::Object(m)
    }
}

/// A form backing object rendered by the `input`/`select` macros: field values already
/// HTML-escaped the way Spring's `th:field` writes them, plus the field errors.
pub fn form_model(values: &[(&str, Option<String>)], result: &BindingResult) -> Value {
    let mut v = Map::new();
    for (field, value) in values {
        let shown = result
            .raw_value(field)
            .map(str::to_string)
            .or_else(|| value.clone())
            .unwrap_or_default();
        v.insert((*field).to_string(), Value::String(html_escape(&shown)));
    }
    json!({ "values": v, "errors": result.errors_model() })
}

/// `@NotBlank`: not null and at least one non-whitespace character (Java
/// `Character.isWhitespace` semantics for the common cases).
fn is_blank(v: &Option<String>) -> bool {
    v.as_deref().is_none_or(|s| s.trim().is_empty())
}

/// Length in UTF-16 units, as `@Size` counts it on a `String`.
fn utf16_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// Bean Validation constraints evaluated for one field, in Hibernate Validator's evaluation
/// order. Hibernate stores the violations in a `HashSet`, so their order in `BindingResult`
/// is not specified; the PetClinic's tests only check the presence of codes. We use the
/// declaration order of the annotations.
enum Constraint {
    NotBlank,
    Size { max: usize },
    Pattern10Digits,
}

fn validate_field(
    result: &mut BindingResult,
    field: &str,
    value: &Option<String>,
    constraints: &[Constraint],
    lang: &str,
) {
    for c in constraints {
        match c {
            Constraint::NotBlank => {
                if is_blank(value) {
                    result.violation(
                        field,
                        "NotBlank",
                        i18n::constraint_message("NotBlank", &[], lang),
                    );
                }
            }
            Constraint::Size { max } => {
                if value.as_deref().is_some_and(|s| utf16_len(s) > *max) {
                    let max = max.to_string();
                    result.violation(
                        field,
                        "Size",
                        i18n::constraint_message("Size", &[("min", "0"), ("max", &max)], lang),
                    );
                }
            }
            Constraint::Pattern10Digits => {
                let ok = value.as_deref().is_none_or(|s| {
                    s.chars().count() == 10 && s.chars().all(|c| c.is_ascii_digit())
                });
                if !ok {
                    // `@Pattern(message = "{telephone.invalid}")`: Spring Boot's
                    // `MessageSourceMessageInterpolator` resolves it from `messages`.
                    result.violation(
                        field,
                        "Pattern",
                        i18n::message_or_code("telephone.invalid", lang),
                    );
                }
            }
        }
    }
}

/// A form value: `Some("")` stays empty (Spring Boot does not register a
/// `StringTrimmerEditor`), a missing parameter leaves the field unchanged.
fn param(web: &WebRequest, name: &str) -> Option<String> {
    web.param(name).map(str::to_string)
}

/// Spring: binding an `Owner` with `setAllowedFields("firstName", "lastName", "address",
/// "city", "telephone")` and validating it (`@Valid Owner owner`).
pub fn bind_owner(web: &WebRequest, mut owner: Owner) -> (Owner, BindingResult) {
    let mut result = BindingResult::default();
    for (name, slot) in [
        ("firstName", &mut owner.first_name),
        ("lastName", &mut owner.last_name),
        ("address", &mut owner.address),
        ("city", &mut owner.city),
        ("telephone", &mut owner.telephone),
    ] {
        if let Some(v) = param(web, name) {
            *slot = Some(v);
        }
    }
    let lang = web.lang().to_string();
    use Constraint::*;
    validate_field(
        &mut result,
        "firstName",
        &owner.first_name,
        &[Size { max: 30 }, NotBlank],
        &lang,
    );
    validate_field(
        &mut result,
        "lastName",
        &owner.last_name,
        &[Size { max: 30 }, NotBlank],
        &lang,
    );
    validate_field(
        &mut result,
        "address",
        &owner.address,
        &[NotBlank, Size { max: 255 }],
        &lang,
    );
    validate_field(
        &mut result,
        "city",
        &owner.city,
        &[NotBlank, Size { max: 80 }],
        &lang,
    );
    validate_field(
        &mut result,
        "telephone",
        &owner.telephone,
        &[NotBlank, Pattern10Digits],
        &lang,
    );
    (owner, result)
}

/// Spring's `typeMismatch` for a `LocalDate` field: `typeMismatch.<field>` from the bundle,
/// falling back to `typeMismatch.date` / `typeMismatch`.
fn type_mismatch(result: &mut BindingResult, field: &str, lang: &str) {
    let code = format!("typeMismatch.{field}");
    let message = i18n::message(&code, lang)
        .or_else(|| i18n::message("typeMismatch.date", lang))
        .unwrap_or_else(|| "invalid date".to_string());
    result
        .errors
        .push((field.to_string(), FieldError { code, message }));
}

/// Parses an ISO date (`@DateTimeFormat(pattern = "yyyy-MM-dd")`). An empty value binds
/// `null` (Spring's formatter returns `null` for empty text).
fn bind_date(
    web: &WebRequest,
    field: &str,
    current: Option<NaiveDate>,
    result: &mut BindingResult,
) -> Option<NaiveDate> {
    let Some(raw) = web.param(field) else {
        return current;
    };
    if raw.is_empty() {
        return None;
    }
    match NaiveDate::parse_from_str(raw, "%Y-%m-%d") {
        Ok(d) if raw.len() == 10 => Some(d),
        _ => {
            result.raw.insert(field.to_string(), raw.to_string());
            type_mismatch(result, field, web.lang());
            current
        }
    }
}

/// The message Spring produces when `PetTypeFormatter#parse` fails for `type` (the
/// `typeMismatch` default message of a `ConversionFailedException`).
fn pet_type_mismatch_message(value: &str) -> String {
    format!(
        "Failed to convert property value of type 'java.lang.String' to required type \
         'org.springframework.samples.petclinic.owner.PetType' for property 'type'; Failed to \
         convert from type [java.lang.String] to type [@jakarta.persistence.ManyToOne \
         @jakarta.persistence.JoinColumn org.springframework.samples.petclinic.owner.PetType] \
         for value [{value}]"
    )
}

/// Spring: binding a `Pet` with `setAllowedFields("name", "birthDate", "type")`, the
/// `PetTypeFormatter`, and `PetValidator` as the binder's validator.
pub fn bind_pet(web: &WebRequest, mut pet: Pet, types: &[PetType]) -> (Pet, BindingResult) {
    let mut result = BindingResult::default();
    if let Some(v) = param(web, "name") {
        pet.name = Some(v);
    }
    pet.birth_date = bind_date(web, "birthDate", pet.birth_date, &mut result);
    if let Some(raw) = web.param("type") {
        if raw.is_empty() {
            pet.pet_type = None;
        } else {
            match types.iter().find(|t| t.name == raw) {
                Some(t) => pet.pet_type = Some(t.clone()),
                None => {
                    result.raw.insert("type".into(), raw.to_string());
                    result.errors.push((
                        "type".into(),
                        FieldError {
                            code: "typeMismatch".into(),
                            message: pet_type_mismatch_message(raw),
                        },
                    ));
                }
            }
        }
    }
    // Spring: `PetValidator#validate`.
    let lang = web.lang().to_string();
    let required = i18n::message_or_code("required", &lang);
    match pet.name.as_deref() {
        Some(n) if !n.trim().is_empty() => {
            if utf16_len(n) > 30 {
                result.reject_value(
                    "name",
                    "size",
                    "Name must be no more than 30 characters",
                    &lang,
                );
            }
        }
        _ => result.violation("name", "required", required.clone()),
    }
    if pet.is_new() && pet.pet_type.is_none() {
        result.violation("type", "required", required.clone());
    }
    if pet.birth_date.is_none() {
        result.violation("birthDate", "required", required);
    }
    (pet, result)
}

/// Spring: binding a `Visit` with `setAllowedFields("date", "description")` and validating it
/// (`@NotBlank @Size(max = 255) description`).
pub fn bind_visit(web: &WebRequest, mut visit: Visit) -> (Visit, BindingResult) {
    let mut result = BindingResult::default();
    visit.date = bind_date(web, "date", visit.date, &mut result);
    if let Some(v) = param(web, "description") {
        visit.description = Some(v);
    }
    let lang = web.lang().to_string();
    use Constraint::*;
    validate_field(
        &mut result,
        "description",
        &visit.description,
        &[NotBlank, Size { max: 255 }],
        &lang,
    );
    (visit, result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use ultrafast_webmvc::Request;
    use ultrafast_webmvc::web::{HttpHeaders, HttpMethod};

    fn form(body: &str) -> WebRequest {
        let mut h = HttpHeaders::new();
        h.add("Content-Type", "application/x-www-form-urlencoded");
        WebRequest::from_request(Arc::new(Request::new(
            HttpMethod::POST,
            "/owners/new",
            h,
            bytes::Bytes::from(body.to_string()),
        )))
    }

    fn types() -> Vec<PetType> {
        vec![
            PetType {
                id: 1,
                name: "cat".into(),
            },
            PetType {
                id: 2,
                name: "dog".into(),
            },
        ]
    }

    /// Spring PetClinic `ValidatorTests#shouldNotValidateWhenFirstNameEmpty`.
    #[test]
    fn owner_with_empty_first_name_is_invalid() {
        let web = form("firstName=&lastName=Smith&address=a&city=b&telephone=1234567890");
        let (_, r) = bind_owner(&web, Owner::default());
        assert!(r.has_field_errors("firstName"));
        assert_eq!(r.all_messages(), vec!["must not be blank"]);
    }

    #[test]
    fn owner_telephone_must_have_ten_digits() {
        let web = form("firstName=a&lastName=b&address=a&city=b&telephone=12ab");
        let (_, r) = bind_owner(&web, Owner::default());
        assert_eq!(
            r.all_messages(),
            vec!["Telephone must be a 10-digit number"]
        );
    }

    /// Spring PetClinic `PetValidatorTests`: name, type and birth date are required.
    #[test]
    fn pet_validator_requires_name_type_and_birth_date() {
        let web = form("name=&birthDate=&type=");
        let (_, r) = bind_pet(&web, Pet::default(), &types());
        assert!(r.has_field_errors("name"));
        assert!(r.has_field_errors("type"));
        assert!(r.has_field_errors("birthDate"));
        assert_eq!(r.all_messages(), vec!["is required"; 3]);
    }

    #[test]
    fn pet_invalid_date_is_a_type_mismatch_plus_required() {
        let web = form("name=Bo&birthDate=abc&type=dog");
        let (pet, r) = bind_pet(&web, Pet::default(), &types());
        assert_eq!(pet.pet_type.map(|t| t.id), Some(2));
        assert_eq!(r.all_messages(), vec!["invalid date", "is required"]);
        assert_eq!(r.raw_value("birthDate"), Some("abc"));
    }

    #[test]
    fn visit_description_must_not_be_blank() {
        let web = form("date=2030-01-01&description=");
        let (v, r) = bind_visit(&web, Visit::new_for_tomorrow());
        assert_eq!(v.date.map(|d| d.to_string()).as_deref(), Some("2030-01-01"));
        assert_eq!(r.all_messages(), vec!["must not be blank"]);
    }
}
