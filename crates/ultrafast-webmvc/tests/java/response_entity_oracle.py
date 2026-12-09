#!/usr/bin/env python3
"""Run the Spring MVC 7.0.11 ResponseEntity oracle using jars in the Maven cache."""

import os
import subprocess
from pathlib import Path

maven = Path(os.environ.get("MAVEN_REPO_LOCAL", Path.home() / ".m2/repository"))
versions = [
    (f"org/springframework/spring-{name}", "7.0.11")
    for name in ("aop", "beans", "context", "core", "expression", "test", "web", "webmvc")
] + [
    ("jakarta/servlet/jakarta.servlet-api", "6.1.0"),
    ("tools/jackson/core/jackson-core", "3.1.8"),
    ("tools/jackson/core/jackson-databind", "3.1.8"),
    ("com/fasterxml/jackson/core/jackson-annotations", "2.21"),
    ("io/micrometer/micrometer-observation", "1.17.1"),
    ("io/micrometer/micrometer-commons", "1.17.1"),
    ("commons-logging/commons-logging", "1.3.6"),
]

jars = [(maven / path / version / f"{Path(path).name}-{version}.jar") for path, version in versions]
classpath = os.pathsep.join(str(jar.resolve(strict=True)) for jar in jars)
java_home = os.environ.get("JAVA_HOME")
java = str(Path(java_home) / "bin/java") if java_home else "java"
subprocess.run(
    [java, "--class-path", classpath, Path(__file__).with_name("ResponseEntityOracle.java")],
    check=True,
)
