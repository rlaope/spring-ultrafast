use serde::Deserialize;
use ultrafast_translate::runtime::{AppMetadata, Origin, PackedResource};

use super::Level;

const PROVIDER: &str = "META-INF/services/org.slf4j.spi.SLF4JServiceProvider";
const LOGBACK: &str = "ch.qos.logback.classic.spi.LogbackServiceProvider";
const INVENTORY: &str = "META-INF/ultrafast/logging/";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Configuration {
    appender: Appender,
    root: Root,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Appender {
    #[serde(rename = "@name")]
    name: String,
    #[serde(rename = "@class")]
    class: String,
    encoder: Encoder,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Encoder {
    pattern: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Root {
    #[serde(rename = "@level")]
    level: String,
    #[serde(rename = "appender-ref")]
    appender: AppenderRef,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppenderRef {
    #[serde(rename = "@ref")]
    name: String,
}

pub(super) enum Token {
    Level,
    Logger,
    Message,
    Newline,
    Literal(String),
}

pub(super) struct Plan {
    pub(super) root: Level,
    pub(super) tokens: Vec<Token>,
}

fn resources<'a>(
    metadata: &'a AppMetadata,
    name: &'a str,
) -> impl Iterator<Item = &'a PackedResource> {
    metadata.resources.iter().filter(move |resource| {
        resource.path == name
            || resource
                .path
                .strip_prefix(INVENTORY)
                .and_then(|suffix| suffix.split_once('/'))
                .is_some_and(|(_, candidate)| candidate == name)
    })
}

fn tokens(mut pattern: &str) -> Option<Vec<Token>> {
    if pattern.contains(['$', '\\', '(', ')', '{', '}']) {
        return None;
    }
    let mut result = Vec::new();
    while !pattern.is_empty() {
        match pattern.find('%') {
            Some(0) => {
                let end = pattern[1..]
                    .find(|ch: char| !ch.is_ascii_alphabetic())
                    .map_or(pattern.len(), |n| n + 1);
                result.push(match &pattern[1..end] {
                    "level" => Token::Level,
                    "logger" => Token::Logger,
                    "msg" => Token::Message,
                    "n" => Token::Newline,
                    _ => return None,
                });
                pattern = &pattern[end..];
            }
            end => {
                let end = end.unwrap_or(pattern.len());
                result.push(Token::Literal(pattern[..end].to_owned()));
                pattern = &pattern[end..];
            }
        }
    }
    Some(result)
}

pub(super) fn plan(metadata: &AppMetadata) -> Result<Plan, (&str, &'static str)> {
    let source = metadata
        .classes
        .iter()
        .find_map(|class| {
            if let Origin::Source { file, .. } = class.origin {
                Some(file)
            } else {
                None
            }
        })
        .unwrap_or("<classpath>");
    if let Some(boot) = metadata.boot_calls.first() {
        return Err((boot.file, "Spring Boot logging configuration"));
    }
    let mut logback = false;
    for provider in resources(metadata, PROVIDER) {
        let text = std::str::from_utf8(provider.bytes)
            .map_err(|_| (provider.origin, "invalid SLF4J provider list"))?;
        for implementation in text
            .lines()
            .map(|line| line.split('#').next().unwrap_or("").trim())
            .filter(|line| !line.is_empty())
        {
            if implementation != LOGBACK {
                return Err((provider.origin, "SLF4J provider other than Logback"));
            }
            logback = true;
        }
    }
    if !logback
        || !metadata
            .classpath
            .iter()
            .any(|class| class.binary_name == LOGBACK)
    {
        return Err((
            source,
            "SLF4J requires the Logback 2.x-API service provider",
        ));
    }
    for name in [
        "META-INF/services/ch.qos.logback.classic.spi.Configurator",
        "logback-test.scmo",
        "logback.scmo",
        "logback.groovy",
        "logback-spring.xml",
    ] {
        if let Some(resource) = resources(metadata, name).next() {
            return Err((resource.origin, "custom Logback configurator"));
        }
    }
    let mut configs = resources(metadata, "logback-test.xml").peekable();
    let mut production = resources(metadata, "logback.xml").peekable();
    let resource = if configs.peek().is_some() {
        let one = configs.next().unwrap();
        if configs.next().is_some() {
            return Err((one.origin, "multiple logback-test.xml resources"));
        }
        one
    } else {
        let one = production.next().ok_or((
            source,
            "default Logback configuration without a console XML configuration",
        ))?;
        if production.next().is_some() {
            return Err((one.origin, "multiple logback.xml resources"));
        }
        one
    };
    let fail = (
        resource.origin,
        "Logback XML outside the single-console configuration",
    );
    let text = std::str::from_utf8(resource.bytes)
        .map_err(|_| fail)?
        .trim();
    // The serde model is deliberately closed. Reject constructs outside that model before XML decoding.
    if !text.starts_with("<configuration>")
        || !text.ends_with("</configuration>")
        || text.contains(['&', '$'])
        || text.contains("<!")
        || text.contains("<?")
    {
        return Err(fail);
    }
    let config: Configuration = quick_xml::de::from_str(text).map_err(|_| fail)?;
    if config.appender.class != "ch.qos.logback.core.ConsoleAppender"
        || config.appender.name != config.root.appender.name
    {
        return Err(fail);
    }
    let root = Level::parse(&config.root.level).ok_or(fail)?;
    let tokens = tokens(config.appender.encoder.pattern.trim()).ok_or(fail)?;
    Ok(Plan { root, tokens })
}

pub fn preflight(metadata: &AppMetadata) -> Result<(), String> {
    plan(metadata).map(|_| ()).map_err(|(file, reason)| {
        format!("UF0100 unsupported {reason} at {file}:1\nhttps://github.com/rlaope/spring-ultrafast/issues/new?template=unsupported-api.yml&title=UF0100%20Logback&fqn=ch.qos.logback.classic.Logger&uf-code=UF0100")
    })
}
