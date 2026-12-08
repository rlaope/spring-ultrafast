//! The view layer. Spring Boot: `ThymeleafViewResolver` + the PetClinic's Thymeleaf templates.
//! Here: a `ViewResolver` bean backed by `minijinja`, with the templates converted one to one
//! (`templates/`, embedded at compile time). Thymeleaf behaviour kept:
//!
//! - every `{{ value }}` is escaped like `th:text` (`& < > " '`); `null` prints nothing;
//! - `msg('code')` is `#{code}` (the PetClinic message bundle in the request locale);
//! - `url('/path')` is `@{/path}`, including Tomcat's `;jsessionid=` URL rewriting;
//! - form values are pre-escaped with Spring's `HtmlUtils.htmlEscape` (what `th:field` does)
//!   and printed with `|safe`.

use std::sync::Arc;

use minijinja::{Environment, State, Value};
use ultrafast::component;
use ultrafast_webmvc::web::MediaType;
use ultrafast_webmvc::{HandlerError, ModelAndView, RenderedView, Request, ViewResolver};

use crate::i18n;
use crate::web::{MODEL_LOCALE, MODEL_URL_SUFFIX, encode_url, escape_text};

/// The converted templates: `(view name, source)`.
const TEMPLATES: &[(&str, &str)] = &[
    (
        "fragments/layout",
        include_str!("../templates/fragments/layout.html"),
    ),
    (
        "fragments/inputField",
        include_str!("../templates/fragments/inputField.html"),
    ),
    (
        "fragments/selectField",
        include_str!("../templates/fragments/selectField.html"),
    ),
    ("welcome", include_str!("../templates/welcome.html")),
    ("error", include_str!("../templates/error.html")),
    (
        "owners/findOwners",
        include_str!("../templates/owners/findOwners.html"),
    ),
    (
        "owners/ownersList",
        include_str!("../templates/owners/ownersList.html"),
    ),
    (
        "owners/ownerDetails",
        include_str!("../templates/owners/ownerDetails.html"),
    ),
    (
        "owners/createOrUpdateOwnerForm",
        include_str!("../templates/owners/createOrUpdateOwnerForm.html"),
    ),
    (
        "pets/createOrUpdatePetForm",
        include_str!("../templates/pets/createOrUpdatePetForm.html"),
    ),
    (
        "pets/createOrUpdateVisitForm",
        include_str!("../templates/pets/createOrUpdateVisitForm.html"),
    ),
    (
        "vets/vetList",
        include_str!("../templates/vets/vetList.html"),
    ),
];

fn lookup_string(state: &State, key: &str) -> String {
    state
        .lookup(key)
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

/// Builds the template environment.
pub fn template_environment() -> Result<Environment<'static>, minijinja::Error> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|_| minijinja::AutoEscape::Html);
    env.set_formatter(|out, _state, value| {
        if value.is_none() || value.is_undefined() {
            return Ok(());
        }
        if value.is_safe() {
            out.write_str(&value.to_string())?;
        } else {
            out.write_str(&escape_text(&value.to_string()))?;
        }
        Ok(())
    });
    env.add_function("msg", |state: &State, code: String| -> String {
        let locale = lookup_string(state, MODEL_LOCALE);
        let lang = locale.split('-').next().unwrap_or("en");
        i18n::message_or_code(&code, lang)
    });
    env.add_function("url", |state: &State, path: String| -> String {
        encode_url(&path, &lookup_string(state, MODEL_URL_SUFFIX))
    });
    for (name, source) in TEMPLATES {
        env.add_template(name, source)?;
    }
    Ok(env)
}

/// A template failed to render. Spring: Thymeleaf's `TemplateProcessingException`.
#[derive(Debug, thiserror::Error)]
#[error("TemplateProcessingException: {0}")]
pub struct TemplateError(pub String);

/// Spring Boot: `ThymeleafViewResolver` (content type `text/html;charset=UTF-8`).
#[component(provides(dyn ViewResolver))]
pub struct TemplateViewResolver {
    #[default(Arc::new(template_environment().expect("the embedded templates parse")))]
    env: Arc<Environment<'static>>,
}

impl TemplateViewResolver {
    /// Renders a view by name with a JSON model (also used by tests).
    pub fn render_view(
        &self,
        name: &str,
        model: &serde_json::Map<String, serde_json::Value>,
    ) -> Result<String, minijinja::Error> {
        let template = self.env.get_template(name)?;
        template.render(Value::from_serialize(model))
    }
}

impl ViewResolver for TemplateViewResolver {
    fn render(
        &self,
        mav: &ModelAndView,
        _req: &Request,
    ) -> Option<Result<RenderedView, HandlerError>> {
        self.env.get_template(&mav.view_name).ok()?;
        let rendered = self
            .render_view(&mav.view_name, &mav.model)
            .map_err(|e| -> HandlerError { Box::new(TemplateError(format!("{e:#}"))) });
        Some(rendered.map(|body| {
            RenderedView {
                body: body.into(),
                content_type: MediaType::parse_media_type("text/html;charset=UTF-8")
                    .unwrap_or_else(|_| MediaType::text_html()),
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn model(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
        let mut m = v.as_object().cloned().unwrap_or_default();
        m.insert(MODEL_LOCALE.into(), json!("en"));
        m.insert(MODEL_URL_SUFFIX.into(), json!(""));
        m
    }

    #[test]
    fn every_template_parses() {
        let env = template_environment().expect("templates");
        for (name, _) in TEMPLATES {
            env.get_template(name).expect(name);
        }
    }

    #[test]
    fn welcome_page_uses_the_layout_and_messages() {
        let r = TemplateViewResolver {
            env: Arc::new(template_environment().expect("templates")),
        };
        let html = r.render_view("welcome", &model(json!({}))).expect("render");
        assert!(html.contains("<title>PetClinic :: a Spring Framework demonstration</title>"));
        assert!(html.contains("<h2>Welcome</h2>"));
        assert!(html.contains("<a class=\"nav-link active\" href=\"/\" title=\"home page\">"));
    }

    #[test]
    fn text_is_escaped_like_thymeleaf_and_urls_are_rewritten() {
        let r = TemplateViewResolver {
            env: Arc::new(template_environment().expect("templates")),
        };
        let mut m = model(json!({
            "owner": { "id": 6, "new": false, "firstName": "O'Brien <b>", "lastName": "Zoë",
                       "address": "a", "city": "b", "telephone": "1", "pets": [] }
        }));
        m.insert(MODEL_URL_SUFFIX.into(), json!(";jsessionid=AB"));
        let html = r.render_view("owners/ownerDetails", &m).expect("render");
        assert!(
            html.contains("<td><b>O&#39;Brien &lt;b&gt; Zoë</b></td>"),
            "{html}"
        );
        assert!(html.contains("href=\"6/edit;jsessionid=AB\""));
        assert!(html.contains("href=\"/resources/css/petclinic.css;jsessionid=AB\""));
    }
}
