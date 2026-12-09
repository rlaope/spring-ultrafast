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


def wildcard(command, work, name):
    with server([*command, "--management.endpoints.web.exposure.include=*"], work, work / f"{name}-wildcard.log") as port:
        def request(path, method="GET", body=None):
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                headers = {"Host": "actuator.test"}
                if body is not None:
                    headers["Content-Type"] = "application/json"
                conn.request(method, "/demo" + path, body=body, headers=headers)
                response = conn.getresponse()
                return response.status, response.read()
            finally:
                conn.close()

        links = json.loads(request("/manage")[1])["_links"]
        assert {"caches", "conditions", "loggers", "sbom", "scheduledtasks", "threaddump"} <= links.keys(), links
        root = json.loads(request("/manage/loggers/ROOT")[1])
        assert root["effectiveLevel"] == "INFO", root
        changed = request("/manage/loggers/ROOT", "POST", b'{"configuredLevel":"DEBUG"}')
        assert changed == (204, b""), changed
        debug = json.loads(request("/manage/loggers/ROOT")[1])
        assert debug["configuredLevel"] == debug["effectiveLevel"] == "DEBUG", debug
        report = json.loads(request("/manage/conditions")[1])["contexts"]["application"]
        assert report["positiveMatches"], report
        dump = json.loads(request("/manage/threaddump")[1])["threads"]
        assert dump and all("threadName" in thread and "threadId" in thread for thread in dump), dump
        assert any(thread.get("stackTrace") for thread in dump), dump
        before = json.loads(request("/manage/caches")[1]); assert before == {"cacheManagers": {}}, before
        cache_miss = request("/count/7"); assert cache_miss == (200, b"loads=1"), cache_miss
        cache_hit = request("/count/7"); assert cache_hit == cache_miss, cache_hit
        cache = json.loads(request("/manage/caches/counts")[1]); assert cache["name"] == "counts" and cache["target"], cache
        cleared = request("/manage/caches/counts", "DELETE"); assert cleared == (204, b""), cleared
        cache_after = request("/count/7"); assert cache_after == (200, b"loads=2"), cache_after
        return links, root, changed, debug, cache_miss, cache_hit, cleared, cache_after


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
        exercised = wildcard(oracle, work, "jvm")
        translated = wildcard(native, work, "native")
        assert exercised == translated, (exercised, translated)
        print("Actuator wildcard: identical discovery and live cache/logger operations; actual JVM and native condition/thread reports")
        properties = app / "src/main/resources/application.properties"
        properties.write_text(properties.read_text().replace("include=health,info", "include=missingendpoint"))
        rejected = subprocess.run([cli, "build", "--java", app, "--out", work / "unsupported"],
                                  cwd=work, env=env, text=True, capture_output=True)
        assert rejected.returncode != 0 and "UF0100 unsupported Actuator endpoint missingendpoint" in rejected.stderr, rejected.stderr
        assert "application.properties:4" in rejected.stderr and "issues/new?template=" in rejected.stderr, rejected.stderr
        print("Unsupported Actuator endpoint rejected before final executable with source and issue URL")


if __name__ == "__main__":
    main()
