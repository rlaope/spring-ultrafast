#!/usr/bin/env python3
"""Run one unchanged Security-enabled Boot fixture on the JVM and native host."""
import argparse
import base64
import hmac
import http.client
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[4]
MINIMVC = REPO / "difftest/minimvc"
sys.path.insert(0, str(MINIMVC))
from compare import server

KEY = b"ultrafast-http-security-fixture-key"
SIGNING_INPUT = b"eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJhbGljZSJ9"
SIGNATURE = base64.urlsafe_b64encode(hmac.digest(KEY, SIGNING_INPUT, "sha256")).rstrip(b"=").decode()
SIGNED = f"{SIGNING_INPUT.decode()}.{SIGNATURE}"
BAD_SIGNATURE = ("A" if SIGNATURE[0] != "A" else "B") + SIGNATURE[1:]
TOKEN = {"Authorization": f"Bearer {SIGNED}"}
CASES = (
    ("anonymous public", "GET", "/public", {}, 200, b"public"),
    ("anonymous private", "GET", "/private", {}, 401, b""),
    ("denied route before MVC", "GET", "/denied", TOKEN, 403, b""),
    ("invalid bearer", "GET", "/private", {"Authorization": "Bearer invalid"}, 401, b""),
    ("wrong JWT signature", "GET", "/private", {"Authorization": f"Bearer {SIGNING_INPUT.decode()}.{BAD_SIGNATURE}"}, 401, b""),
    ("JWT with extra segment", "GET", "/private", {"Authorization": f"Bearer {SIGNED}."}, 401, b""),
    ("valid signed bearer", "GET", "/private", TOKEN, 200, b"alice"),
    ("authenticated MVC can use a real repository", "GET", "/secured-record", TOKEN, 200, b"alice:stored"),
    ("no authentication leak", "GET", "/private", {}, 401, b""),
    ("ignored verb and path", "POST", "/ignored", {"X-Fixture": "stop"}, 200, b"ignored"),
    ("ignored path with other verb", "GET", "/ignored", {}, 401, b""),
    ("unmatched route still secured", "GET", "/absent", {}, 401, b""),
    ("error dispatch does not reuse successful authentication", "GET", "/absent", {**TOKEN, "Accept": "application/json"}, 401, b""),
    ("Java filter short circuit precedes controller", "GET", "/private", {"X-Fixture": "stop"}, 202, b""),
    ("Java filter cannot change committed MVC response", "GET", "/private", {**TOKEN, "X-Fixture": "after"}, 200, b"alice"),
    ("CORS preflight before authentication", "OPTIONS", "/private", {"Origin": "http://localhost:3000",
        "Access-Control-Request-Method": "GET", "Access-Control-Request-Headers": "authorization"}, 200, b""),
    ("CORS denied preflight", "OPTIONS", "/private", {"Origin": "https://elsewhere.invalid",
        "Access-Control-Request-Method": "GET"}, 403, b"Invalid CORS request"),
    ("CORS with the other configured origin", "GET", "/private", {**TOKEN, "Origin": "http://localhost:3001"}, 200, b"alice"),
    ("anonymous principal on a permitted route", "GET", "/anonymous", {}, 200, b"anonymousUser"),
    ("principal type mismatch returns null", "GET", "/type-mismatch", TOKEN, 200, b"null"),
    ("strict principal mismatch reaches typed advice", "GET", "/strict-type", TOKEN, 404, b"incompatible principal"),
    ("allowed origin still requires authentication", "GET", "/private", {"Origin": "http://localhost:3000"}, 401, b""),
)
DEFAULT_CASES = (
    ("JSON is not cached", "GET", "/private", {"Accept": "application/json"}, 401, b""),
    ("XHR is not cached", "GET", "/private", {"Accept": "text/html", "X-Requested-With": "XMLHttpRequest"}, 401, b""),
    ("authenticated bearer is not saved as a session", "GET", "/private", TOKEN, 200, b"alice"),
    ("browser request is cached", "GET", "/private", {"Accept": "text/html"}, 401, b""),
    ("saved cookie does not resume on another Host", "GET", "/private?continue", {**TOKEN, "Host": "other.invalid"}, 200, b"alice"),
    ("resume with saved cookie and bearer", "GET", "/private?continue", TOKEN, 200, b"alice"),
    ("saved cookie alone does not authenticate", "GET", "/private?continue", {"Accept": "application/json"}, 401, b""),
)
TRANSPORT = {"connection", "content-length", "date", "keep-alive", "transfer-encoding"}


def trace(command, work, name, cases=CASES):
    results = []
    cookie = None
    with server(command, work, work / f"{name}.log") as port:
        for label, method, path, headers, _, _ in cases:
            headers = dict(headers)
            if "saved cookie" in label and cookie:
                headers["Cookie"] = cookie
            connection = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
            try:
                connection.request(method, path, headers=headers)
                response = connection.getresponse()
                def visible_value(key, value):
                    if key.lower() != "set-cookie":
                        return value
                    pair, delim, attrs = value.partition(";")
                    return pair.partition("=")[0] + "=<session>" + delim + attrs
                visible = tuple(sorted((key.lower(), visible_value(key, value)) for key, value in response.getheaders()
                                       if key.lower() not in TRANSPORT))
                saved = response.getheader("Set-Cookie")
                if saved:
                    cookie = saved.partition(";")[0]
                results.append((response.status, visible, response.read()))
            finally:
                connection.close()
    return results


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--jvm-only", action="store_true")
    parser.add_argument("--boot-version", default="4.2.0", choices=("4.1.2", "4.2.0"))
    args = parser.parse_args()
    env = dict(os.environ, CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen"),
               CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="3", PYTHONDONTWRITEBYTECODE="1")
    java = Path(env["JAVA_HOME"]) / "bin/java" if "JAVA_HOME" in env else "java"
    cli = Path(env.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    with tempfile.TemporaryDirectory(prefix="security-boot-") as temp:
        work = Path(temp)
        app = work / "app"
        app.mkdir()
        shutil.copytree(HERE / "src", app / "src")
        shutil.copytree(MINIMVC / ".mvn", app / ".mvn")
        shutil.copy2(MINIMVC / "mvnw", app / "mvnw")
        (app / "pom.xml").write_text((HERE / "pom.xml").read_text().replace(
            "<version>4.2.0</version>", f"<version>{args.boot_version}</version>", 1))
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, env=env, check=True)
        jvm = trace([java, "-jar", app / "target/security-probe-0.0.1.jar"], work, "jvm")
        for (name, _, _, _, status, body), result in zip(CASES, jvm, strict=True):
            if (result[0], result[2]) != (status, body):
                raise SystemExit(f"JVM {name}: expected {(status, body)!r}, observed {result!r}")
        jvm_default = trace([java, "-jar", app / "target/security-probe-0.0.1.jar", "--probe.stateless=false"], work, "jvm-default", DEFAULT_CASES)
        for (name, _, _, _, status, body), result in zip(DEFAULT_CASES, jvm_default, strict=True):
            cookie = any(header == "set-cookie" for header, _ in result[1])
            if (result[0], result[2], cookie) != (status, body, name == "browser request is cached"):
                raise SystemExit(f"JVM {name}: unexpected status, body or session: {result!r}")
        print(f"JVM Boot {args.boot_version} security oracle: {len(jvm) + len(jvm_default)} cases")
        if args.jvm_only:
            return
        command = [cli, "build", "--java", app]
        native_build = subprocess.run([*command, "--out", work / "native"], cwd=work,
                                      env=env, check=False, capture_output=True, text=True)
        if native_build.returncode:
            raise SystemExit(native_build.stderr)
        binary = native_build.stdout.strip()
        native = trace([binary], work, "native")
        native_default = trace([binary, "--probe.stateless=false"], work, "native-default", DEFAULT_CASES)
        jvm += jvm_default
        native += native_default
        different = 0
        for (name, *_), expected, actual in zip(CASES + DEFAULT_CASES, jvm, native, strict=True):
            if actual != expected:
                different += 1
                print(f"DIFF {name}:\n  JVM {expected!r}\n  native {actual!r}")
            else:
                print(f"ok {name}")
        print(f"{len(jvm)} cases: {len(jvm) - different} identical, {different} different")
        if different:
            raise SystemExit((work / "native.log").read_text())
        source = app / "src/main/java/probe/SecurityProbe.java"
        original = source.read_text()
        source.write_text(original.replace("http.csrf(AbstractHttpConfigurer::disable);",
                                           "http.httpBasic(org.springframework.security.config.Customizer.withDefaults());"))
        rejected = subprocess.run([*command, "--check-only"], cwd=work, env=env, capture_output=True, text=True)
        if rejected.returncode != 1 or not all(part in rejected.stderr for part in (
            "UF0001 unsupported org.springframework.security.config.annotation.web.builders.HttpSecurity#httpBasic",
            "SecurityProbe.java:", "issues/new?template=unsupported-api.yml",
        )):
            raise SystemExit(f"unsupported builder call was not rejected: {rejected.stderr}")
        print("Unsupported builder call rejected with Java location and issue URL")
        source.write_text(original.replace("@AuthenticationPrincipal FixturePrincipal",
                                           '@AuthenticationPrincipal(expression = "name") FixturePrincipal'))
        rejected = subprocess.run([*command, "--out", work / "invalid-principal"], cwd=work, env=env, capture_output=True, text=True)
        if rejected.returncode != 1 or not all(part in rejected.stderr for part in (
            "UF0100 unsupported @AuthenticationPrincipal expression", "SecurityProbe.java:",
            "issues/new?template=unsupported-api.yml",
        )):
            raise SystemExit(f"unsupported principal expression was not rejected: {rejected.stderr}")
        print("Unsupported principal expression rejected with Java location and issue URL")
        source.write_text(original.replace("    @Bean\n    WebSecurityCustomizer", "    private Object self() { return webSecurityCustomizer(); }\n\n    @Bean\n    WebSecurityCustomizer"))
        rejected = subprocess.run([*command, "--check-only"], cwd=work, env=env, capture_output=True, text=True)
        if rejected.returncode != 1 or not all(part in rejected.stderr for part in (
            "direct use of a proxied Spring Security @Bean factory", "SecurityProbe.java:", "issues/new?template=unsupported-api.yml",
        )):
            raise SystemExit(f"proxied bean factory call was not rejected: {rejected.stderr}")
        print("Proxied bean factory call rejected with Java location and issue URL")
        source.write_text(original.replace("    @Bean\n    SecurityFilterChain", "    SecurityFilterChain")
                          .replace("@Configuration\n", "@Configuration(proxyBeanMethods = false)\n"))
        rejected = subprocess.run([*command, "--out", work / "missing-chain"], cwd=work, env=env, capture_output=True, text=True)
        if rejected.returncode != 1 or not all(part in rejected.stderr for part in (
            "UF0100 unsupported translated Spring Security requires one servlet SecurityFilterChain bean",
            "SecurityProbe.java:", "issues/new?template=unsupported-api.yml",
        )):
            raise SystemExit(f"missing filter chain was not rejected: {rejected.stderr}")
        print("Missing filter chain rejected before building the executable")


if __name__ == "__main__":
    main()
