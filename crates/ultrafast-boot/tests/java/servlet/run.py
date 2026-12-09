#!/usr/bin/env python3
"""Compare a real Boot servlet's first requests and same-heap identity."""
import argparse
import http.client
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[4]
MINIMVC = REPO / "difftest/minimvc"
sys.path.insert(0, str(MINIMVC))
from compare import Case, exchange, server


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--postgres", action="store_true", help="use two fresh PostgreSQL databases")
    args = parser.parse_args()
    jvm_db_args, native_db_args = [], []
    if args.postgres:
        jvm_url = os.environ.get("SERVLET_ORACLE_JDBC_URL", "")
        native_url = os.environ.get("SERVLET_NATIVE_JDBC_URL", "")
        if not jvm_url.startswith("jdbc:postgresql:") or not native_url.startswith("jdbc:postgresql:") or jvm_url == native_url:
            parser.error("set SERVLET_ORACLE_JDBC_URL and SERVLET_NATIVE_JDBC_URL to distinct fresh PostgreSQL databases")
        jvm_db_args = [f"--spring.datasource.url={jvm_url}"]
        native_db_args = [f"--spring.datasource.url={native_url}"]
    java_home = os.environ.get("JAVA_HOME")
    java = str(pathlib.Path(java_home) / "bin/java") if java_home else "java"
    cli = pathlib.Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/boot-host"))
    with tempfile.TemporaryDirectory(prefix="boot-servlet-golden-") as temp:
        work = pathlib.Path(temp)
        app = work / "app"
        app.mkdir()
        shutil.copytree(HERE / "src", app / "src")
        shutil.copytree(MINIMVC / ".mvn", app / ".mvn")
        shutil.copy2(HERE / "pom.xml", app / "pom.xml")
        shutil.copy2(MINIMVC / "mvnw", app / "mvnw")
        subprocess.run(["./mvnw", "-q", "package"], cwd=app, check=True)
        command = [cli, "build", "--java", app, "--out", work / "native"]
        result = subprocess.run(command, cwd=work, env=env, capture_output=True, text=True)
        if result.returncode:
            raise SystemExit(result.stderr)
        paths = (
            "/probe/echo", "/probe/alias", "/probe/echo", "/probe/alias",
            "/probe/item/42", "/probe/item/7?limit=&brief=yes&tag=Spring+Boot",
            "/probe/item/9223372036854775807?limit=3&brief=1",
            "/probe/item/-0x8000000000000000?limit=%20%231f%20&brief=ON",
            "/probe/query?name=A%26B&name=C+%E2%98%95", "/probe/query?name%5B%5D=fallback",
        )
        cases = [Case(path, path) for path in paths] + [
            Case("present entity", "/probe/result/1"),
            Case("absent entity", "/probe/result/0", 404),
            Case("typed advice", "/probe/result/-1", 404),
            Case("form response status", "/probe/result/7?source=query", 201,
                 form={"phrase": "<New & Name>", "source": "body"}),
            Case("view with ModelAndView", "/probe/model/map"),
            Case("view with Model", "/probe/model/name"),
            Case("view retains the original heap", "/probe/model/map"),
            Case("form prefill", "/probe/model/form", witness='value="seed"'),
            Case("blank constrained field", "/probe/model/form", witness="Title is required",
                 form={"title": "  ", "secret": "forbidden"}),
            Case("long constrained field", "/probe/model/form", witness="Title is long",
                 form={"title": "a" * 6}),
            Case("date binding failure", "/probe/model/form", witness='value="2025-02-29"',
                 form={"title": "safe", "date": "2025-02-29"}),
            Case("redirect saves flash", "/probe/model/form", 302,
                 form={"title": "safe", "date": "2024-02-29"}),
            Case("different query does not consume flash", "/probe/model/notice?once=no"),
            Case("redirect target consumes flash", "/probe/model/notice?once=yes", witness="2024-02-29"),
            Case("flash is not replayed", "/probe/model/notice?once=yes"),
            Case("repository found", "/probe/repo/find/1", witness="Apple"),
            Case("repository absent", "/probe/repo/find/99", witness="absent"),
            Case("JPQL scalar", "/probe/repo/label/2", witness="label=Apricot"),
            Case("derived page", "/probe/repo/starts?prefix=Ap&page=0", witness="2:1"),
            Case("outside derived page", "/probe/repo/starts?prefix=Ap&page=2", witness="2:0"),
            Case("case-sensitive prefix", "/probe/repo/starts?prefix=ap&page=0", witness="0:0"),
            Case("literal LIKE wildcard", "/probe/repo/starts?prefix=%25&page=0", witness="0:0"),
            Case("save assigned key", "/probe/repo/store/10", witness="true:Cherry", form={"label": "Cherry"}),
            Case("read back assigned key", "/probe/repo/find/10", witness="Cherry"),
            Case("update assigned key", "/probe/repo/store/10", witness="true:Berry", form={"label": "Berry"}),
            Case("read updated key", "/probe/repo/label/10", witness="label=Berry"),
            Case("cache loads once", "/probe/advice/cache/1", witness="loads=1"),
            Case("cache hit", "/probe/advice/cache/1", witness="loads=1"),
            Case("cache self-invocation bypasses advice", "/probe/advice/self-cache/2", witness="sum=5"),
            Case("self-call did not publish to cache", "/probe/advice/cache/2", witness="loads=4"),
            Case("tx commits", "/probe/advice/save/11", 200, "saved", {"label": "Commit"}),
            Case("committed row", "/probe/repo/find/11", witness="Commit"),
            Case("tx rollback", "/probe/advice/save/12?fail=true", 404, "not found", {"label": "Rollback"}),
            Case("rolled back row absent", "/probe/repo/find/12", witness="absent"),
            Case("tx self-invocation bypasses advice", "/probe/advice/self-save/13", 404,
                 "not found", {"label": "Direct"}),
            Case("self-invoked save committed in repository", "/probe/repo/find/13", witness="Direct"),
            Case("class route prefix and inferred model name", "/probe/display/7/detail", witness="<p>7</p>"),
            Case("class route alias and inferred model name", "/probe/show/19/detail", witness="<p>19</p>"),
            Case("identity assigned to persisted entity", "/probe/codes", witness="true:1:Alpha code", form={"name": "Alpha code"}),
            Case("second generated identity", "/probe/codes", witness="true:2:Beta code", form={"name": "Beta code"}),
            Case("read inherited identity and column", "/probe/codes/1", witness="Alpha code"),
            Case("base Repository searches mapped column", "/probe/codes/search?name=Bet", witness="matches=1"),
            Case("empty repository key caches a collection", "/probe/codes/cached", witness="true:2"),
            Case("Pageable cache uses structural equality", "/probe/codes/cached-page?page=0&size=1", witness="true:2:1"),
            Case("write does not evict either key", "/probe/codes", witness="true:3:Gamma code", form={"name": "Gamma code"}),
            Case("empty key retains its original detached values", "/probe/codes/cached", witness="true:2"),
            Case("same page key returns prior total", "/probe/codes/cached-page?page=0&size=1", witness="true:2:1"),
            Case("page index distinguishes keys", "/probe/codes/cached-page?page=1&size=1", witness="true:3:1"),
            Case("page size distinguishes keys", "/probe/codes/cached-page?page=0&size=2", witness="true:3:2"),
            Case("unique violation reaches translated integrity catch", "/probe/codes/constraint", witness="integrity:true", form={"name": "Alpha code", "broad": "0"}),
            Case("integrity exception inherits data access root", "/probe/codes/constraint", witness="data-access:true", form={"name": "Beta code", "broad": "1"}),
            Case("failed write preserves original row", "/probe/codes/search?name=Al", witness="matches=1"),
            Case("pattern rejects Unicode digit", "/probe/model/form", witness=r"\d{10}",
                 form={"title": "safe", "phone": "123456789\u0660"}),
            Case("pattern accepts ASCII digits", "/probe/model/form", 302,
                 form={"title": "safe", "phone": "1234567890"}),
            Case("custom validator resolves specific message code", "/probe/model/custom", witness="Already used by a different entry", form={"title": "taken"}),
            Case("custom validator uses default message", "/probe/model/custom", witness="Not allowed", form={"title": "blocked"}),
            Case("custom validator replaces default", "/probe/model/custom", witness="accepted", form={"title": ""}),
            Case("model factory without optional id", "/probe/draft", witness='value="new"'),
            Case("model factory receives boxed optional id", "/probe/draft/7", witness='value="seed-7"'),
            Case("implicit bean binds inherited fields, dates and custom value", "/probe/draft/7",
                 witness='value="2024-02-29"', form={"title": "edited", "date": "2024-02-29", "choice": "alpha"}),
            Case("custom conversion failure is a binding error", "/probe/draft/7",
                 witness="Choice error", form={"title": "edited", "choice": "unknown"}),
            Case("redirect substitutes path and formats ordered query attributes", "/probe/model/route/7?title=A+B%26C", 302),
            Case("redirect consumes explicit path attribute", "/probe/model/override/7?target=other+id", 302),
        ]
        locale_cases = [
            Case("locale default", "/probe/locale", witness="Hello there"),
            Case("query changes locale", "/probe/locale?language=de-DE", witness="Guten Tag"),
            Case("session preserves locale", "/probe/locale", witness="Guten Tag"),
            Case("empty parameter clears locale", "/probe/locale?language=", witness="Hello there"),
        ]

        def locale_trace(port):
            jar = {}
            return [exchange(port, case, jar) for case in locale_cases]

        def body_trace(port):
            actual = []
            for accept in (None, "application/json", "application/xml", "text/xml",
                           "application/json;q=0.5, application/xml;q=0.9", "application/unknown"):
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=5)
                try:
                    conn.request("GET", "/probe/bean-body", headers={"Accept": accept} if accept else {})
                    response = conn.getresponse()
                    actual.append((response.status, response.getheader("Content-Type"), response.read()))
                finally:
                    conn.close()
            return actual

        with server([java, "-jar", str(app / "target/servlet-probe-0.0.1.jar"), *jvm_db_args], work, work / "jvm.log") as port:
            cookies = {}
            jvm = [exchange(port, case, cookies) for case in cases]
            jvm_locale = locale_trace(port)
            jvm_body = body_trace(port)
        with server([result.stdout.strip(), *native_db_args], work, work / "native.log") as port:
            cookies = {}
            native = [exchange(port, case, cookies) for case in cases]
            native_locale = locale_trace(port)
            native_body = body_trace(port)
        marker = b"servlet-probe on Boot 4.2.0\n\n"
        if not all((work / name).read_bytes().startswith(marker) for name in ("jvm.log", "native.log")):
            raise SystemExit("Default console mode did not print matching packed banners")
        print("Default console mode matched the JVM packed text banner")
        expected = [(200, f"Hello:{i}".encode()) for i in range(10, 14)]
        expected += [(200, value.encode()) for value in (
            "42:10:false:null", "7:10:true:Spring Boot", "9223372036854775807:3:true:null",
            "-9223372036854775808:31:true:null",
            "A&B,C ☕", "fallback",
        )]
        expected += [(200, b"found"), (404, b""), (404, b"not found"),
                     (201, b"7:<New & Name>:query,body")]
        expected += [(200, f"<!DOCTYPE html>\n<p>{index}</p>\n".encode()) for index in range(1, 4)]
        if [(status, body) for status, _, _, body in jvm[:len(expected)]] != expected:
            raise SystemExit(f"JVM did not observe the expected startup state: {jvm!r}")
        form_start = len(expected)
        for case, actual in zip(cases[form_start:], jvm[form_start:], strict=True):
            if actual[0] != case.status or case.witness.encode() not in actual[3]:
                raise SystemExit(f"JVM form oracle error: {case.name}: {actual!r}")
        assert b"<span>kept</span>" in jvm[form_start + 1][3]
        assert jvm[form_start + 4][1][1] == "/probe/model/notice;jsessionid=<session>?once=yes"
        assert jvm[form_start + 4][2]
        assert b"2024-02-29" not in jvm[form_start + 5][3] and b"2024-02-29" not in jvm[form_start + 7][3]
        if jvm[-2][1][1] != "/probe/model/7/target?kind=route&page=1&title=A+B%26C#result" or jvm[-1][1][1] != "/probe/model/other%20id/target":
            raise SystemExit(f"unexpected JVM locations: {jvm[-2:]!r}")
        draft_responses = {case.name: response[3] for case, response in zip(cases, jvm, strict=True) if case.path.startswith("/probe/draft")}
        if (b'value="beta" selected="selected"' not in draft_responses["model factory receives boxed optional id"]
                or b'value="alpha" selected="selected"' not in draft_responses["implicit bean binds inherited fields, dates and custom value"]):
            raise SystemExit(f"JVM did not select the formatted options: {draft_responses!r}")
        if native != jvm:
            mismatch = "\n".join(f"{case.name}:\nJVM: {expected!r}\nNative: {actual!r}"
                                 for case, expected, actual in zip(cases, jvm, native)
                                 if expected != actual)
            raise SystemExit(f"Servlet differential failed:\n{mismatch}\n"
                             f"Native log:\n{(work / 'native.log').read_text()}")
        for case, oracle, actual in zip(locale_cases, jvm_locale, native_locale, strict=True):
            if oracle != actual or oracle[0] != 200 or case.witness.encode() not in oracle[3]:
                raise SystemExit(f"Locale differential failed: {case.name}\nJVM: {oracle!r}\nNative: {actual!r}")
        if jvm_locale[0][2] or not jvm_locale[1][2] or jvm_locale[2][2] or jvm_locale[3][2]:
            raise SystemExit(f"JVM locale session cookie was not created exactly once: {jvm_locale!r}")
        print(f"{len(locale_cases)} locale cases identical: messages, locale header, session creation and clear")
        if jvm_body != native_body:
            raise SystemExit(f"Negotiated body differential failed:\nJVM: {jvm_body!r}\nNative: {native_body!r}")
        if (jvm_body[0] != (200, "application/json", b'{"entries":[{"derived":3,"label":"Un & deux"}]}')
                or b"<entries><label>Un &amp; deux</label></entries>" not in jvm_body[2][2]
                or jvm_body[4] != jvm_body[2] or jvm_body[5] != (406, None, b"")):
            raise SystemExit(f"Unexpected JVM JSON/XML negotiation: {jvm_body!r}")
        print(f"{len(jvm_body)} object body negotiations identical: live JSON, JAXB, weighted Accept and 406")
        backend = "PostgreSQL" if args.postgres else "H2"
        print(f"{len(cases)} servlet cases identical ({backend}): live models, form POST, responses and typed advice")

        source = app / "src/main/java/servletprobe/ServletProbe.java"
        original = source.read_text(encoding="utf-8")
        source.write_text(original.replace("String echo()", "String echo(int argument)"), encoding="utf-8")
        rejected = subprocess.run([*command[:-1], work / "invalid-native"], cwd=work, env=env,
                                  capture_output=True, text=True)
        if rejected.returncode == 0 or not all(token in rejected.stderr for token in (
                "UF0100 unsupported translated handler argument needs one @PathVariable or @RequestParam",
                "servletprobe/ServletProbe.java:", "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"unsupported servlet handler was not rejected: {rejected.stderr}")
        print("Unsupported servlet handler rejected at its annotation before final build")

        source.write_text(original, encoding="utf-8")
        view_source = source.with_name("ViewPages.java")
        view_original = view_source.read_text(encoding="utf-8")
        view_source.write_text(view_original.replace('new ModelAndView("live", model)',
                                          'new ModelAndView("live", (java.util.Map<String, Object>) model)'),
                          encoding="utf-8")
        bad_map = subprocess.run([*command[:-1], work / "invalid-model"], cwd=work, env=env,
                                 capture_output=True, text=True)
        if bad_map.returncode == 0 or not all(token in bad_map.stderr for token in (
                "UF0001 unsupported org.springframework.web.servlet.ModelAndView#<init>",
                "servletprobe/ViewPages.java:", "requires attributed type org.springframework.ui.ModelMap",
                "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"unsupported model constructor argument was not rejected: {bad_map.stderr}")
        print("Unsupported model constructor argument rejected at its call site")
        view_source.write_text(view_original, encoding="utf-8")
        form_source = source.with_name("FormPages.java")
        form_original = form_source.read_text(encoding="utf-8")
        form_source.write_text(form_original.replace('iso = DateTimeFormat.ISO.DATE',
                                                      'iso = DateTimeFormat.ISO.DATE, pattern = "dd/MM/uuuu"'),
                               encoding="utf-8")
        bad_formatter = subprocess.run([*command[:-1], work / "invalid-formatter"], cwd=work, env=env,
                                       capture_output=True, text=True)
        if bad_formatter.returncode == 0 or not all(token in bad_formatter.stderr for token in (
                "UF0100 unsupported translated LocalDate field only supports the ISO DATE formatter",
                "servletprobe/FormPages.java:", "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"unsupported formatter was not rejected: {bad_formatter.stderr}")
        print("Unsupported formatter rejected at the field annotation")
        form_source.write_text(form_original, encoding="utf-8")
        schema = app / "src/main/resources/schema.sql"
        schema.write_text("-- original schema origin\nCREATE VIEW unsupported AS SELECT 1;\n", encoding="utf-8")
        invalid_sql = subprocess.run([*command[:-1], work / "invalid-sql"], cwd=work, env=env,
                                     capture_output=True, text=True)
        if invalid_sql.returncode == 0 or not all(token in invalid_sql.stderr for token in (
                "UF0300 unsupported H2", "src/main/resources/schema.sql:2",
                "issues/new?template=unsupported-api.yml")):
            raise SystemExit(f"unsupported H2 initialization was not rejected: {invalid_sql.stderr}")
        print("Classpath-selected H2 rejected unsupported packed SQL before final build")


if __name__ == "__main__":
    main()
