#!/usr/bin/env python3
"""Compare the mounted Boot JSON/validation/Pageable seam without a database."""
import http.client
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
REF = Path(os.environ.get("REALWORLD_REF", REPO.parent / "spring-ultrafast-ref/realworld"))
PIN = "c3db51391d5365ad2795dff4a38f9ab3da1775df"
sys.path.insert(0, str(REPO / "difftest/minimvc"))
from compare import server  # type: ignore[import-not-found]

CASES = (
    ("shared mapper and factory identity", "GET", "/mapper", None, 200,
     b'{"item":{"label":"from JSON","email":"codec"}}'),
    ("default Pageable", "GET", "/items", None, 200, b"0:20"),
    ("custom page and size", "GET", "/items?offset=2&limit=7", None, 200, b"2:7"),
    ("parameter-conditioned method", "GET", "/items?offset=1&limit=3&name=Alice", None, 200, b"Alice:1:3"),
    ("wrapped JSON and translated path conversion", "PUT", "/items/Alice",
     b'{"item":{"label":"live","email":"alice@example.test"}}', 200,
     b'{"item":{"label":"Alice:live","email":"alice@example.test"}}'),
    ("invalid record email", "PUT", "/items/Alice",
     b'{"item":{"label":"live","email":"not an email"}}', 400, None),
    ("invalid record NotBlank", "PUT", "/items/Alice",
     b'{"item":{"label":"","email":"alice@example.test"}}', 400, None),
    ("malformed JSON", "PUT", "/items/Alice", b'{"item":', 400, None),
    ("missing body", "PUT", "/items/Alice", b"", 400, None),
    ("wrong wrapper", "PUT", "/items/Alice", b'{"other":{"label":"live"}}', 400, None),
    ("original FieldError in typed advice", "PUT", "/validated",
     b'{"item":{"label":"valid","email":"broken"}}', 400, b"email:must be a well-formed email address"),
    ("void implicit 200", "DELETE", "/implicit-status", None, 200, b""),
    ("void 204", "DELETE", "/items/Alice", None, 204, b""),
    ("controller-local exception", "DELETE", "/items/missing", None, 404, b""),
)


def replay(command, work, name):
    log = work / f"{name}.log"
    results = []
    with server(command, work, log) as port:
        for case, method, path, body, status, expected in CASES:
            conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                headers = {"Accept": "application/json, application/problem+json", "Accept-Language": "en"}
                if body is not None:
                    headers["Content-Type"] = "application/json"
                conn.request(method, path, body, headers)
                response = conn.getresponse()
                result = (response.status, response.getheader("Content-Type"), response.read())
            finally:
                conn.close()
            if result[0] != status or (expected is not None and result[2] != expected):
                raise AssertionError(f"{name}: {case}: unexpected {result!r}\n{log.read_text()}")
            results.append(result)
    return results


def main():
    cli = Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve(strict=True)
    java = Path(os.environ["JAVA_HOME"]) / "bin/java"
    outputs = REPO / "target/difftest"
    outputs.mkdir(parents=True, exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="rw2-mvc.", dir=outputs))
    print(f"MVC fixture: {work}", flush=True)
    app = work / "app"
    shutil.copytree(HERE / "mvc-fixture", app)
    wrapper = subprocess.check_output(["git", "-C", REF, "archive", PIN, "gradlew", "gradle/wrapper"])
    subprocess.run(["tar", "-x", "-C", app], input=wrapper, check=True)
    gradle = ["./gradlew", "--no-daemon"]
    subprocess.run([*gradle, "bootJar"], cwd=app, check=True)
    jvm = replay([java, "-jar", app / "build/libs/realworld-mvc-fixture.jar"], work, "jvm")
    build = app / "build.gradle"
    source = build.read_text()
    old = "id 'org.springframework.boot'"
    if source.count(old) != 1:
        raise AssertionError("fixture must contain exactly one Spring Boot plugin id")
    build.write_text(source.replace(old, "id 'io.github.rlaope.ultrafast'"))
    env = dict(os.environ, ULTRAFAST=str(cli), CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen"))
    subprocess.run([*gradle, "--include-build", REPO / "plugins/gradle", "build"], cwd=app, env=env, check=True)
    native = replay([app / "build/native/realworld-mvc-fixture"], work, "native")
    # RFC 9457 `instance` is the actual request path; both applications use
    # random loopback ports, but neither includes the origin in these bodies.
    diffs = [(case[0], a, b) for case, a, b in zip(CASES, jvm, native, strict=True) if a != b]
    for case, a, b in diffs:
        print(f"{case}:\n  JVM    {a!r}\n  native {b!r}")
    print(f"MVC fixture: {len(CASES) - len(diffs)}/{len(CASES)} identical, {len(diffs)} different")
    if diffs:
        return 1
    probe = app / "src/main/java/mvcprobe/Probe.java"
    original = probe.read_text()
    unsupported = (
        ("body target", 'public String put(@Valid @RequestBody Input input) { return input.label(); }',
         'public String put(@RequestBody Object input) { return "unreachable"; }',
         "JSON type java.lang.Object is not a translated Java class"),
        ("Email regexp", '@Email String email', '@Email(regexp = "custom") String email',
         "Email constraint or constraint options"),
        ("enhanced factory call", 'Input data = reader.read(', 'new Factories().codec(null); Input data = reader.read(',
         "direct use of a proxied Spring @Bean factory"),
    )
    for name, old, new, diagnostic in unsupported:
        if original.count(old) != 1:
            raise AssertionError(f"expected one mutation site for {name}")
        probe.write_text(original.replace(old, new))
        red = subprocess.run([*gradle, "--include-build", REPO / "plugins/gradle", "bootJar"],
                             cwd=app, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        if red.returncode == 0 or not all(word in red.stdout for word in (
                diagnostic, "mvcprobe/Probe.java:", "issues/new?template=unsupported-api.yml")):
            raise AssertionError(f"expected source-located {name} rejection:\n{red.stdout}")
        print(f"Rejected unsupported {name} with source and issue URL")
    return 0


if __name__ == "__main__":
    sys.exit(main())
