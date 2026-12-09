use super::{App, BuildTool, checked, message};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Debug, Deserialize, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum Smoke {
    NotRun,
    NotApplicable,
    NativeBuildError {
        detail: String,
    },
    JavaBuildError {
        detail: String,
    },
    ProbeError {
        detail: String,
    },
    Different {
        matched: usize,
        different: Vec<String>,
    },
    Matched {
        urls: usize,
    },
}

impl Smoke {
    pub fn label(&self) -> &'static str {
        match self {
            Self::NotRun => "not run",
            Self::NotApplicable => "not applicable",
            Self::NativeBuildError { .. } => "native build error",
            Self::JavaBuildError { .. } => "Java build error",
            Self::ProbeError { .. } => "probe error",
            Self::Different { .. } => "different",
            Self::Matched { .. } => "matched",
        }
    }
}

pub fn run(app: &App, cli: &Path, project: &Path, checkout: &Path) -> Smoke {
    if app.smoke_urls.is_empty() {
        return Smoke::NotApplicable;
    }
    // The CLI's --out is a workspace directory, not an executable. Every
    // corpus worker needs its own target because the binary name is fixed.
    let target = checkout.join("corpus-cargo");
    let native = target.join("release").join(format!(
        "ultrafast-generated{}",
        std::env::consts::EXE_SUFFIX
    ));
    if let Err(error) = checked(
        Command::new(cli)
            .current_dir(project)
            .env("CARGO_TARGET_DIR", &target)
            .args([
                "build",
                "--java",
                ".",
                "--java-release",
                &app.java.to_string(),
                "--out",
            ])
            .arg(checkout.join("corpus-generated")),
    ) {
        return Smoke::NativeBuildError {
            detail: message(&error, checkout),
        };
    }
    if !native.is_file() {
        return Smoke::NativeBuildError {
            detail: "native CLI did not produce the generated executable".into(),
        };
    }
    let jar = match java_build(app, project) {
        Ok(path) => path,
        Err(error) => {
            return Smoke::JavaBuildError {
                detail: message(&error, checkout),
            };
        }
    };
    match compare(app, project, &jar, &native) {
        Ok(result) => result,
        Err(error) => Smoke::ProbeError {
            detail: message(&error, checkout),
        },
    }
}

fn java_build(app: &App, project: &Path) -> Result<PathBuf, String> {
    let output = match app.build_tool {
        BuildTool::Maven => {
            checked(
                Command::new(project.join("mvnw"))
                    .current_dir(project)
                    .args(["-B", "-q", "-Dmaven.test.skip=true", "package"]),
            )?;
            "target"
        }
        BuildTool::Gradle => {
            checked(
                Command::new(project.join("gradlew"))
                    .current_dir(project)
                    .args(["--no-daemon", "--no-configuration-cache", "-q", "bootJar"]),
            )?;
            "build/libs"
        }
    };
    let mut jars = Vec::new();
    for entry in fs::read_dir(project.join(output)).map_err(|err| err.to_string())? {
        let path = entry.map_err(|err| err.to_string())?.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.ends_with(".jar")
            && !["-plain.jar", "-sources.jar", "-javadoc.jar", "-tests.jar"]
                .iter()
                .any(|suffix| name.ends_with(suffix))
            && path.is_file()
        {
            jars.push(path);
        }
    }
    match jars.as_slice() {
        [jar] => Ok(jar.clone()),
        _ => Err(format!(
            "expected one Java application JAR in {output}; found {}",
            jars.len()
        )),
    }
}

struct Server(Child);
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[derive(Debug, PartialEq, Eq)]
struct Response {
    metadata: Vec<u8>,
    body: Vec<u8>,
}

fn compare(app: &App, project: &Path, jar: &Path, native: &Path) -> Result<Smoke, String> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    drop(listener);
    // Reuse the same origin for absolute links in HTML and HAL responses.
    let java = std::env::var_os("JAVA_HOME").map_or_else(
        || PathBuf::from("java"),
        |home| PathBuf::from(home).join("bin/java"),
    );
    let expected = request_all(Command::new(java).arg("-jar").arg(jar), project, app, port)
        .map_err(|err| format!("Java smoke: {err}"))?;
    let actual = request_all(&mut Command::new(native), project, app, port)
        .map_err(|err| format!("native smoke: {err}"))?;
    let different: Vec<_> = app
        .smoke_urls
        .iter()
        .zip(expected.iter().zip(actual.iter()))
        .filter_map(|(url, (java, native))| (java != native).then_some(url.clone()))
        .collect();
    if different.is_empty() {
        Ok(Smoke::Matched {
            urls: expected.len(),
        })
    } else {
        Ok(Smoke::Different {
            matched: expected.len() - different.len(),
            different,
        })
    }
}

fn request_all(
    command: &mut Command,
    project: &Path,
    app: &App,
    port: u16,
) -> Result<Vec<Response>, String> {
    let log = tempfile::tempfile().map_err(|err| err.to_string())?;
    if app.profile == "default" {
        command.env_remove("SPRING_PROFILES_ACTIVE");
    } else {
        command.env("SPRING_PROFILES_ACTIVE", &app.profile);
    }
    let mut server = Server(
        command
            .current_dir(project)
            .env("SERVER_ADDRESS", "127.0.0.1")
            .env("SERVER_PORT", port.to_string())
            .stdin(Stdio::null())
            .stdout(log.try_clone().map_err(|err| err.to_string())?)
            .stderr(log.try_clone().map_err(|err| err.to_string())?)
            .spawn()
            .map_err(|err| err.to_string())?,
    );
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(status) = server.0.try_wait().map_err(|err| err.to_string())? {
            return Err(format!("app exited before listening: {status}"));
        }
        if TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_ok() {
            break;
        }
        if Instant::now() >= deadline {
            return Err("app did not listen within 60 seconds".into());
        }
        thread::sleep(Duration::from_millis(150));
    }
    let body = tempfile::NamedTempFile::new().map_err(|err| err.to_string())?;
    app.smoke_urls
        .iter()
        .map(|url| {
            let metadata = checked(
                Command::new("curl")
                    .args([
                        "--disable",
                        "--noproxy",
                        "*",
                        "--silent",
                        "--show-error",
                        "--globoff",
                        "--path-as-is",
                        "--max-time",
                        "10",
                        "--write-out",
                        "%{http_code}\n%{content_type}\n%header{location}",
                        "--output",
                    ])
                    .arg(body.path())
                    .arg(format!("http://127.0.0.1:{port}{url}")),
            )?
            .stdout;
            if metadata.len() < 3
                || !matches!(metadata[0], b'2' | b'3')
                || !metadata[..3].iter().all(u8::is_ascii_digit)
            {
                return Err(format!(
                    "{url}: expected successful or redirect response, got {}",
                    String::from_utf8_lossy(&metadata[..metadata.len().min(3)])
                ));
            }
            Ok(Response {
                metadata,
                body: fs::read(body.path()).map_err(|err| err.to_string())?,
            })
        })
        .collect()
}
