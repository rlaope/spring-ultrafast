#!/usr/bin/env python3
"""Compare the real Jackson 3 build against the translated heap on pinned RealWorld DTOs."""
import argparse
import difflib
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


FIXTURE = Path(__file__).resolve().parent
ROOT = FIXTURE.parents[3]
PIN = "c3db513"
PACKAGE = Path("io/github/raeperd/realworld")
MAIN = "io.github.raeperd.realworld.application.user.JacksonGolden"
DTO = (
    "application/article/ArticleModel", "application/article/ArticlePostRequestDTO",
    "application/article/ArticlePutRequestDTO", "application/article/MultipleArticleModel",
    "application/article/comment/CommentModel", "application/article/comment/CommentPostRequestDTO",
    "application/article/comment/MultipleCommentModel", "application/tag/TagsModel",
    "application/user/ProfileModel", "application/user/UserLoginRequestDTO",
    "application/user/UserModel", "application/user/UserPostRequestDTO",
    "application/user/UserPutRequestDTO", "infrastructure/jwt/UserJWTPayload",
)
# The unchanged Java dependencies referenced by those DTOs, even by methods not
# called by the probe. Do not stub them or strip methods from the DTO sources.
DOMAIN = (
    "article/Article", "article/ArticleContents", "article/ArticleTitle",
    "article/ArticleUpdateRequest", "article/comment/Comment", "article/tag/Tag",
    "jwt/JWTPayload", "user/Email", "user/Image", "user/Password", "user/Profile",
    "user/User", "user/UserName", "user/UserSignUpRequest", "user/UserUpdateRequest",
)


def lower(source, cp, out, main, env):
    subprocess.run(["cargo", "run", "-q", "-p", "ultrafast-jackson", "--example", "dto-golden",
                    "--target-dir", ROOT / "target", "--", source, cp, out, main],
                   cwd=ROOT, env=env, check=True)


def check_located_rejection(work, cp, command, env):
    source = work / "unsupported"
    java = source / "src/main/java"
    java.mkdir(parents=True)
    shutil.copyfile(FIXTURE / "unsupported/UnsupportedGolden.java", java / "UnsupportedGolden.java")
    out = work / "generated-unsupported"
    lower(source, cp, out, "golden.UnsupportedGolden", env)
    result = subprocess.run([*command, "jackson-preflight"], cwd=out, env=env,
                            capture_output=True, text=True)
    required = ("UF0001 unsupported com.fasterxml.jackson.annotation.JsonTypeInfo",
                "visible=Constant", "UnsupportedGolden.java:8", "template=unsupported-api.yml")
    if not result.returncode or not all(part in result.stderr for part in required):
        raise SystemExit(f"missing located Jackson preflight rejection: {result.stderr}")
    print("Jackson preflight rejects visible type IDs at their source with an issue URL")


def run(args):
    java = Path(os.environ["JAVA_HOME"]) / "bin"
    with tempfile.TemporaryDirectory(prefix="rwa-jackson-") as folder:
        work = Path(folder)
        app = work / "realworld"
        app.mkdir()
        archive = subprocess.check_output(["git", "-C", args.realworld, "archive", PIN])
        subprocess.run(["tar", "-x", "-C", app], input=archive, check=True)
        cp_file = work / "classpath"
        subprocess.run(["bash", "gradlew", "--no-daemon", "-q", "-I", FIXTURE / "classpath.gradle",
                        f"-Drwa.cp={cp_file}", "classes", "rwaClasspath"], cwd=app, check=True)
        runtime = cp_file.read_text().split(os.pathsep)
        jars = os.pathsep.join(artifact for artifact in runtime if artifact.endswith(".jar"))
        cp_file.write_text(jars)
        probe = work / "probe"
        src = probe / "src/main/java"
        for relative in (*DTO, *(f"domain/{name}" for name in DOMAIN)):
            path = PACKAGE / f"{relative}.java"
            (src / path).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(app / "src/main/java" / path, src / path)
        for source in FIXTURE.glob("*.java"):
            shutil.copyfile(source, src / source.name)
        classes = work / "classes"
        subprocess.run([java / "javac", "--release", "25", "-encoding", "UTF-8", "-cp", jars,
                        "-d", classes, *sorted(src.rglob("*.java"))], check=True)
        expected = subprocess.check_output([java / "java", "-cp", os.pathsep.join((str(classes), jars)), MAIN])
        if args.jvm_only:
            print(expected.decode("utf-8"), end="")
            return
        env = dict(os.environ, CARGO_INCREMENTAL="0", CARGO_BUILD_JOBS="3")
        generated = work / "generated"
        lower(probe, cp_file, generated, MAIN, env)
        command = ["cargo", "run", "--release", "--quiet", "--target-dir",
                   ROOT / "target/ultrafast-gen-rwa", "--bin"]
        subprocess.run([*command, "jackson-preflight"], cwd=generated, env=env, check=True)
        actual = subprocess.check_output([*command, "ultrafast-generated"], cwd=generated, env=env)
        if not expected or expected != actual:
            raise SystemExit("".join(difflib.unified_diff(
                expected.decode("utf-8").splitlines(keepends=True),
                actual.decode("utf-8").splitlines(keepends=True), fromfile="Jackson 3", tofile="native")))
        print(f"Jackson 3 / translated RealWorld: {len(actual.splitlines())} byte-identical observations")
        check_located_rejection(work, cp_file, command, env)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--realworld", type=Path, required=True)
    parser.add_argument("--jvm-only", action="store_true")
    run(parser.parse_args())
