#!/usr/bin/env python3
"""Compare Actuator and translated routes on the same actual servlet listener."""
import http.client
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[4]
sys.path.insert(0, str(REPO / "difftest/minimvc"))
from compare import server  # pyright: ignore[reportMissingImports]


def replay(command, work, name, suffix=(), health_groups=True):
    expected_links = {"self", "health", "health-path", "info"}
    responses = []
    with server([*command, *suffix], work, work / f"{name}.log") as port:
        for path in ("/demo/hello", "/demo/manage", "/demo/manage/health", "/demo/manage/info"):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                conn.request("GET", path, headers={"Host": "actuator.test"})
                response = conn.getresponse()
                body = response.read()
                assert response.status == 200, (name, path, response.status, body)
                media = response.headers.get_content_type()
                if path.endswith("/hello"):
                    assert media == "text/plain" and body == b"from the translated controller"
                else:
                    assert media == "application/vnd.spring-boot.actuator.v3+json", (name, path, media)
                    body = json.loads(body)
                    if path == "/demo/manage":
                        assert set(body["_links"]) == expected_links, body
                    elif path.endswith("/health"):
                        expected: dict[str, str | list[str]] = {"status": "UP"}
                        if health_groups:
                            expected["groups"] = ["liveness", "readiness"]
                        assert body == expected, body
                    else:
                        assert body == {}, body
                responses.append((response.status, media, body))
            finally:
                conn.close()
    return responses


def supplemental(command, work, name):
    args = ["--management.endpoints.web.exposure.include=health,info,sbom,scheduledtasks"]
    result = []
    with server([*command, *args], work, work / f"{name}-supplemental.log") as port:
        for path in ("sbom", "sbom/application", "sbom/missing", "scheduledtasks"):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                conn.request("GET", "/demo/manage/" + path)
                response = conn.getresponse()
                result.append((response.status, response.getheader("Content-Type"), response.read()))
            finally:
                conn.close()
    return result


def main():
    java_home = os.environ.get("JAVA_HOME")
    java = str(pathlib.Path(java_home) / "bin/java") if java_home else "java"
    cli = pathlib.Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/pc3-actuator"))
    with tempfile.TemporaryDirectory(prefix="actuator-host-golden-") as temp:
        work = pathlib.Path(temp)
        app = work / "app"
        wrapper = REPO / "difftest/minimvc"
        shutil.copytree(HERE / "src", app / "src")
        shutil.copytree(wrapper / ".mvn", app / ".mvn")
        shutil.copy2(wrapper / "mvnw", app / "mvnw")
        shutil.copy2(HERE / "pom.xml", app / "pom.xml")
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, check=True)
        jar, = (app / "target").glob("*.jar")
        oracle = [java, "-jar", jar]
        jvm = replay(oracle, work, "jvm")
        subprocess.run([cli, "build", "--java", app, "--out", work / "native"],
                       cwd=work, env=env, check=True)
        native = [pathlib.Path(env["CARGO_TARGET_DIR"]) / "release/ultrafast-generated"]
        assert jvm == replay(native, work, "native")
        probes = ["--management.endpoint.health.probes.enabled=false"]
        assert replay(oracle, work, "jvm-probes", probes, False) == replay(
            native, work, "native-probes", probes, False)
        print(f"Actuator and Java MVC: {2 * len(jvm)} HTTP responses identical")
        extra = supplemental(oracle, work, "jvm")
        candidate = supplemental(native, work, "native")
        assert extra == candidate, (extra, candidate)
        assert extra[0][0] == 200 and json.loads(extra[0][2]) == {"ids": ["application"]}, extra
        assert extra[1][0:2] == (200, "application/vnd.cyclonedx+json"), extra
        assert extra[1][2] == (app / "src/main/resources/META-INF/sbom/bom.json").read_bytes(), extra
        assert extra[2][0] == 404 and extra[2][2] == b"", extra
        assert extra[3][0] == 200 and json.loads(extra[3][2]) == {"cron": [], "custom": [], "fixedDelay": [], "fixedRate": []}, extra
        print(f"{len(extra)} SBOM/scheduled task HTTP responses identical")
        properties = app / "src/main/resources/application.properties"
        properties.write_text(properties.read_text().replace("include=health,info", "include=*"))
        rejected = subprocess.run([cli, "build", "--java", app, "--out", work / "unsupported"],
                                  cwd=work, env=env, text=True, capture_output=True)
        assert rejected.returncode != 0 and "UF0100 unsupported Actuator endpoint" in rejected.stderr, rejected.stderr
        assert "application.properties:4" in rejected.stderr and "issues/new?template=" in rejected.stderr, rejected.stderr
        assert "loggers" in rejected.stderr and "threaddump" in rejected.stderr, rejected.stderr
        print("Actuator wildcard: rejected before final executable with source and issue URL")


if __name__ == "__main__":
    main()
