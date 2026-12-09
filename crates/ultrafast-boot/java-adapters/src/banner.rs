//! The translated application sees Boot's banner mode and its packed text resource.
use ultrafast_boot::unsupported;
use ultrafast_context::StandardEnvironment;
use ultrafast_translate::runtime::{AnnotationSite, AppMetadata, PackedResource};

const MODE: &str = "spring.main.banner-mode";
const DEFAULT: &str = r#"
  .   ____          _            __ _ _
 /\\ / ___'_ __ _ _(_)_ __  __ _ \ \ \ \
( ( )\___ | '_ | '_| | '_ \/ _` | \ \ \ \
 \\/  ___)| |_)| | | | | || (_| |  ) ) ) )
  '  |____| .__|_| |_|_| |_\__, | / / / /
 =========|_|==============|___/=/_/_/_/

"#;

pub(super) struct Plan {
    version: Option<&'static str>,
    origin: (&'static str, usize),
    resource: Option<&'static PackedResource>,
}

impl Plan {
    pub fn new(metadata: &AppMetadata, app: &AnnotationSite) -> Self {
        let version = metadata
            .classpath
            .iter()
            .find(|class| class.binary_name == "org.springframework.boot.SpringBootVersion")
            .and_then(|class| class.entry.rsplit(['/', '\\']).next())
            .and_then(|name| name.strip_prefix("spring-boot-")?.strip_suffix(".jar"));
        let origin = metadata
            .resources
            .iter()
            .find(|resource| resource.path == "application.properties")
            .and_then(|resource| {
                std::str::from_utf8(resource.bytes)
                    .ok()?
                    .lines()
                    .enumerate()
                    .filter(|(_, line)| {
                        line.trim_start()
                            .strip_prefix(MODE)
                            .is_some_and(|tail| tail.starts_with(['=', ':', ' ', '\t']))
                    })
                    .map(|(line, _)| (resource.origin, line + 1))
                    .last()
            })
            .unwrap_or((app.file, app.line));
        let resource = metadata
            .resources
            .iter()
            .find(|resource| resource.path == "banner.txt");
        Self {
            version,
            origin,
            resource,
        }
    }

    pub fn text(&self, env: &StandardEnvironment) -> Result<String, String> {
        let invalid = |what: &str| {
            ultrafast_boot::unsupported_api("UF0100", MODE, what, self.origin.0, self.origin.1)
        };
        let mode = env
            .get_property_or(MODE, "console")
            .map_err(|error| invalid(&error.to_string()))?;
        match mode.trim().to_ascii_lowercase().as_str() {
            "off" => return Ok(String::new()),
            "console" => (),
            _ => {
                return Err(invalid(
                    "translated Boot supports banner modes off and console",
                ));
            }
        }
        let location = env
            .get_property_or("spring.banner.location", "classpath:banner.txt")
            .map_err(|e| invalid(&e.to_string()))?;
        let charset = env
            .get_property_or("spring.banner.charset", "UTF-8")
            .map_err(|e| invalid(&e.to_string()))?;
        if location != "classpath:banner.txt" || !charset.eq_ignore_ascii_case("UTF-8") {
            return Err(invalid(
                "translated Boot banners require the default classpath location and UTF-8",
            ));
        }
        if let Some(resource) = self.resource {
            let at = |what: &str| unsupported("UF0100", what, resource.origin, 1);
            let contents = std::str::from_utf8(resource.bytes).map_err(|e| at(&e.to_string()))?;
            let version = self.version.unwrap_or_default();
            let text = contents.replace("${spring-boot.version}", version).replace(
                "${spring-boot.formatted-version}",
                &format!(" (v{version})"),
            );
            return env
                .resolve_placeholders(&format!("{text}\n"))
                .map_err(|error| at(&error.to_string()));
        }
        let tagline = " :: Spring Boot :: ";
        let version = format!(" (v{})", self.version.unwrap_or("null"));
        let padding = " ".repeat(42usize.saturating_sub(tagline.len() + version.len()));
        Ok(format!("{DEFAULT}{tagline}{padding}{version}\n\n"))
    }
}
