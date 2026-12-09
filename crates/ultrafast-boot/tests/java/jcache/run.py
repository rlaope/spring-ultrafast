#!/usr/bin/env python3
"""Compare translated Boot cache startup and advice against the real JVM providers."""
import argparse
import os
import pathlib
import shutil
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.request

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parents[4]


def probe(command, app, expected):
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        port = listener.getsockname()[1]
    with tempfile.TemporaryFile(mode="w+b") as log:
        process = subprocess.Popen([*command, f"--server.port={port}",
                                    "--server.address=127.0.0.1"], cwd=app,
                                   stdout=log, stderr=subprocess.STDOUT)
        try:
            origin = f"http://127.0.0.1:{port}"
            values = []
            for key in (1, 1, 2, 1):
                for _ in range(200):
                    if process.poll() is not None:
                        raise RuntimeError(f"server exited with {process.returncode}")
                    try:
                        with urllib.request.urlopen(f"{origin}/cache/{key}", timeout=2) as reply:
                            values.append((reply.status, reply.headers.get_content_type(),
                                           reply.read().decode()))
                        break
                    except urllib.error.URLError as error:
                        if not isinstance(error.reason, ConnectionError):
                            raise
                        time.sleep(0.1)
                else:
                    raise RuntimeError("server did not become ready")
            assert values == [(200, "text/plain", body) for body in expected], values
            return values
        except Exception:
            log.seek(0)
            print(log.read().decode(errors="replace"))
            raise
        finally:
            process.terminate()
            try:
                process.wait(timeout=10)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check-only", action="store_true")
    args = parser.parse_args()
    java_home = os.environ.get("JAVA_HOME")
    java = str(pathlib.Path(java_home) / "bin/java") if java_home else "java"
    cli = pathlib.Path(os.environ.get("ULTRAFAST", REPO / "target/debug/ultrafast")).resolve()
    env = dict(os.environ, CARGO_BUILD_JOBS="3", CARGO_INCREMENTAL="0",
               CARGO_TARGET_DIR=str(REPO / "target/ultrafast-gen/pc3-cache"))
    for jcache in (True, False):
        with tempfile.TemporaryDirectory(prefix="boot-cache-golden-") as tmp:
            work = pathlib.Path(tmp)
            app = work / "app"
            shutil.copytree(HERE / "src", app / "src")
            shutil.copy2(HERE / "pom.xml", app / "pom.xml")
            wrapper = REPO / "difftest/minimvc"
            shutil.copytree(wrapper / ".mvn", app / ".mvn")
            shutil.copy2(wrapper / "mvnw", app / "mvnw")
            goals = ["./mvnw", "-q", "-Pjcache"] if jcache else ["./mvnw", "-q"]
            cp = work / "classpath"
            subprocess.run([*goals, "package", "dependency:build-classpath",
                            f"-Dmdep.outputFile={cp}"], cwd=app, check=True)
            base = "1:true:true:false" if jcache else "0:false:false:false"
            expected = [f"{base}:{n}" for n in (1, 1, 2, 1)]
            jar, = (app / "target").glob("*.jar")
            jvm = probe([java, "-jar", jar], app, expected)
            cmd = [cli, "build", "--java", app, "--classpath", cp]
            if args.check_only:
                cmd.append("--check-only")
            else:
                cmd.extend(["--out", work / "native"])
            subprocess.run(cmd, cwd=work, env=env, check=True)
            if not args.check_only:
                native = probe([pathlib.Path(env["CARGO_TARGET_DIR"]) / "release/ultrafast-generated"],
                               app, expected)
                assert jvm == native
                print(f"{'JCache' if jcache else 'Caffeine alone'}: {len(native)} HTTP responses identical")


if __name__ == "__main__":
    main()
