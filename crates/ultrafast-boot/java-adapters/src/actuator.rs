//! Classpath-selected Boot servlet Actuator integration.
use ultrafast_boot::Plan;
use ultrafast_translate::runtime::{AnnotationSite, AppMetadata};

const WEB_ENDPOINTS: &str =
    "org.springframework.boot.actuate.autoconfigure.endpoint.web.WebEndpointAutoConfiguration";
const EXPOSURE: &str = "management.endpoints.web.exposure.include";

// Boot 4.x endpoint classes, not the Rust support list. Keep known unsupported
// built-ins here so Java's exposure selection fails closed instead of removing them.
const ENDPOINTS: &[(&str, &str)] = &[
    (
        "beans",
        "org.springframework.boot.actuate.beans.BeansEndpoint",
    ),
    (
        "conditions",
        "org.springframework.boot.actuate.autoconfigure.condition.ConditionsReportEndpoint",
    ),
    (
        "configprops",
        "org.springframework.boot.actuate.context.properties.ConfigurationPropertiesReportEndpoint",
    ),
    (
        "env",
        "org.springframework.boot.actuate.env.EnvironmentEndpoint",
    ),
    (
        "health",
        "org.springframework.boot.health.actuate.endpoint.HealthEndpoint",
    ),
    ("info", "org.springframework.boot.actuate.info.InfoEndpoint"),
    (
        "loggers",
        "org.springframework.boot.actuate.logging.LoggersEndpoint",
    ),
    (
        "mappings",
        "org.springframework.boot.actuate.web.mappings.MappingsEndpoint",
    ),
    (
        "metrics",
        "org.springframework.boot.micrometer.metrics.actuate.endpoint.MetricsEndpoint",
    ),
    (
        "scheduledtasks",
        "org.springframework.boot.actuate.scheduling.ScheduledTasksEndpoint",
    ),
    ("sbom", "org.springframework.boot.actuate.sbom.SbomEndpoint"),
    (
        "threaddump",
        "org.springframework.boot.actuate.management.ThreadDumpEndpoint",
    ),
];

fn complete_inventory(metadata: &AppMetadata) -> bool {
    let boot_42 = metadata.classpath.iter().any(|item| {
        item.binary_name == "org.springframework.boot.SpringBootVersion"
            && item.entry.rsplit(['/', '\\']).next() == Some("spring-boot-4.2.0.jar")
    });
    if !boot_42 {
        return false;
    }
    // Boot 4.2 defaults: shutdown and heapdump have access NONE; startup,
    // audit and exchanges require a separately supplied runtime bean (not
    // linked by translated Boot). Logfile is checked against the active env.
    const INFRASTRUCTURE_AND_DORMANT: &[&str] = &[
        "org.springframework.boot.actuate.autoconfigure.endpoint.condition.ConditionalOnAvailableEndpoint",
        "org.springframework.boot.actuate.audit.AuditEventsEndpoint",
        "org.springframework.boot.actuate.context.ShutdownEndpoint",
        "org.springframework.boot.actuate.logging.LogFileWebEndpoint",
        "org.springframework.boot.actuate.management.HeapDumpWebEndpoint",
        "org.springframework.boot.actuate.startup.StartupEndpoint",
        "org.springframework.boot.actuate.web.exchanges.HttpExchangesEndpoint",
        "org.springframework.boot.webmvc.autoconfigure.actuate.web.ManagementErrorEndpoint",
        "org.springframework.boot.cache.actuate.endpoint.CachesEndpoint",
        "org.springframework.boot.micrometer.metrics.actuate.endpoint.PrometheusScrapeEndpoint",
    ];
    !metadata.classpath.iter().any(|item| {
        let name = item.binary_name;
        name.contains(".actuate.")
            && name.ends_with("Endpoint")
            && !name.starts_with("org.springframework.boot.actuate.endpoint.")
            && !INFRASTRUCTURE_AND_DORMANT.contains(&name)
            && !ENDPOINTS.iter().any(|(_, known)| *known == name)
    })
}

pub(super) fn has_actuator(metadata: &AppMetadata) -> bool {
    metadata
        .classpath
        .iter()
        .any(|class| class.binary_name == WEB_ENDPOINTS)
}

pub(super) fn register(
    plan: Plan,
    metadata: &AppMetadata,
    application: &AnnotationSite,
    servlet: bool,
    cache_manager: bool,
) -> Plan {
    let has_class = |name| {
        metadata
            .classpath
            .iter()
            .any(|class| class.binary_name == name)
    };
    if !servlet || !has_class(WEB_ENDPOINTS) {
        return plan;
    }
    let endpoints = ENDPOINTS
        .iter()
        .filter(|(_, class)| has_class(*class))
        .map(|(id, _)| *id);
    let caches = (cache_manager
        && has_class("org.springframework.boot.cache.actuate.endpoint.CachesEndpoint"))
    .then_some("caches");
    // PrometheusScrapeEndpoint itself is in the metrics module even when the
    // actual registry is absent. Its auto-configuration also requires the registry.
    let prometheus = has_class("io.micrometer.prometheusmetrics.PrometheusMeterRegistry")
        .then_some("prometheus");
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
                        .strip_prefix(EXPOSURE)
                        .is_some_and(|value| value.starts_with(['=', ':', ' ', '\t']))
                })
                .map(|(line, _)| (resource.origin, line + 1))
                .last()
        });
    let (file, line) = origin.unwrap_or((application.file, application.line));
    ultrafast_actuator::register_translated_servlet(
        plan,
        file,
        line,
        endpoints.chain(caches).chain(prometheus),
        complete_inventory(metadata),
        ultrafast_actuator::Sboms::from_resources(
            metadata
                .resources
                .iter()
                .map(|resource| (resource.path, resource.bytes)),
        ),
    )
}
