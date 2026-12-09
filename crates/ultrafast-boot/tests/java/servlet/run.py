#!/usr/bin/env python3
"""Compare a real Boot servlet's first requests and same-heap identity."""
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
        ]
        with server([java, "-jar", str(app / "target/servlet-probe-0.0.1.jar")], work, work / "jvm.log") as port:
            jvm = [exchange(port, case, {}) for case in cases]
        with server([result.stdout.strip()], work, work / "native.log") as port:
            native = [exchange(port, case, {}) for case in cases]
        expected = [(200, f"Hello:{i}".encode()) for i in range(10, 14)]
        expected += [(200, value.encode()) for value in (
            "42:10:false:null", "7:10:true:Spring Boot", "9223372036854775807:3:true:null",
            "-9223372036854775808:31:true:null",
            "A&B,C ☕", "fallback",
        )]
        expected += [(200, b"found"), (404, b""), (404, b"not found"),
                     (201, b"7:<New & Name>:query,body")]
        expected += [(200, f"<!DOCTYPE html>\n<p>{index}</p>\n".encode()) for index in range(1, 4)]
        if [(status, body) for status, _, _, body in jvm] != expected:
            raise SystemExit(f"JVM did not observe the expected startup state: {jvm!r}")
        if native != jvm:
            raise SystemExit(f"Servlet differential failed:\nJVM: {jvm!r}\nNative: {native!r}")
        print(f"{len(cases)} servlet cases identical: live models, form POST, responses and typed advice")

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
