use ultrafast_web::{CorsConfiguration, HttpMethod};
use ultrafast_webmvc::{Request, Response};

pub type Headers = Vec<(&'static str, String)>;

pub(crate) fn process(
    request: &Request,
    config: &CorsConfiguration,
) -> Result<Headers, Box<Response>> {
    process_optional(request, Some(config))
}

/// Evaluate CORS before the security chain using the selected MVC mapping.
pub fn process_optional(
    request: &Request,
    config: Option<&CorsConfiguration>,
) -> Result<Headers, Box<Response>> {
    let mut headers = Vec::from([
        ("Vary", "Origin".into()),
        ("Vary", "Access-Control-Request-Method".into()),
        ("Vary", "Access-Control-Request-Headers".into()),
    ]);
    let Some(origin) = request.header("Origin") else {
        return Ok(headers);
    };
    let same_origin = request.header("Host").is_some_and(|host| {
        origin
            .strip_prefix("http://")
            .is_some_and(|origin_host| origin_host.eq_ignore_ascii_case(host))
    });
    if same_origin {
        return Ok(headers);
    }
    let rejected = || {
        let mut response = Response::new();
        response.set_status(403u16);
        response.set_body("Invalid CORS request");
        Box::new(apply(response, headers.clone()))
    };
    let preflight = request.method() == &HttpMethod::OPTIONS
        && request.header("Access-Control-Request-Method").is_some();
    let Some(config) = config else {
        return if preflight {
            Err(rejected())
        } else {
            Ok(headers)
        };
    };
    let allowed = config
        .check_origin(Some(origin))
        .ok()
        .flatten()
        .ok_or_else(&rejected)?;
    let requested_method = if preflight {
        request
            .header("Access-Control-Request-Method")
            .map(HttpMethod::value_of)
    } else {
        Some(request.method().clone())
    };
    let methods = config
        .check_http_method(requested_method.as_ref())
        .ok_or_else(&rejected)?;
    let requested_headers: Vec<_> = request
        .header("Access-Control-Request-Headers")
        .into_iter()
        .flat_map(|value| value.split(',').map(str::trim))
        .collect();
    let allowed_headers = config.check_headers(Some(&requested_headers));
    if preflight && allowed_headers.is_none() {
        return Err(rejected());
    }
    headers.push(("Access-Control-Allow-Origin", allowed));
    if config.get_allow_credentials() == Some(true) {
        headers.push(("Access-Control-Allow-Credentials", "true".into()));
    }
    if config.get_allow_private_network() == Some(true)
        && request.header("Access-Control-Request-Private-Network") == Some("true")
    {
        headers.push(("Access-Control-Allow-Private-Network", "true".into()));
    }
    if let Some(exposed) = config.get_exposed_headers() {
        headers.push(("Access-Control-Expose-Headers", exposed.join(",")));
    }
    if preflight {
        headers.push((
            "Access-Control-Allow-Methods",
            methods
                .iter()
                .map(HttpMethod::to_string)
                .collect::<Vec<_>>()
                .join(","),
        ));
        if let Some(allowed) = allowed_headers.filter(|allowed| !allowed.is_empty()) {
            headers.push(("Access-Control-Allow-Headers", allowed.join(", ")));
        }
        if let Some(age) = config.get_max_age() {
            headers.push(("Access-Control-Max-Age", age.to_string()));
        }
    }
    Ok(headers)
}

pub fn apply(mut response: Response, headers: Headers) -> Response {
    for (name, value) in headers {
        if name == "Vary" {
            let present = response.headers().get(name).is_some_and(|values| {
                values
                    .iter()
                    .flat_map(|v| v.split(','))
                    .any(|item| item.trim().eq_ignore_ascii_case(&value))
            });
            if !present {
                response.headers_mut().add(name, value);
            }
        } else {
            response.set_header(name, value);
        }
    }
    response
}
