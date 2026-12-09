#!/usr/bin/env python3
"""Opt-in HTTP oracle for issue URLs emitted by the pinned builds and a scratch app."""
import argparse
import os
import shutil
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import subprocess
import tempfile
from urllib.parse import parse_qs, urlparse

FORM = 'https://github.com/rlaope/spring-ultrafast/issues/new?'
PINS = (
    ('spring-petclinic', 17, '1a87d2987d2cb7bd4247859db286b068cad1c40c', 'PetClinicApplication', '4.2.0'),
    ('realworld', 25, 'c3db51391d5365ad2795dff4a38f9ab3da1775df', 'RealWorldApplication', '4.1.2'),
)


def query(link):
    return {k: v[0] for k, v in parse_qs(urlparse(link).query, strict_parsing=True).items() if len(v) == 1}


def verify(cli, root, wanted, args=()):
    result = subprocess.run([cli, 'build', '--java', root, *args], capture_output=True, text=True, timeout=360)
    verify_result(root, result, wanted)


def verify_result(root, result, wanted):
    if result.returncode == 0:
        raise AssertionError(f'{root.name}: build unexpectedly succeeded')
    links = [line.strip() for line in result.stderr.splitlines() if line.strip().startswith(FORM)]
    compiled = {(query(link)['uf-code'], query(link)['fqn']): link for link in links}
    if len(links) != len(wanted) or set(compiled) != {(code, fqn) for code, fqn, *_ in wanted}:
        raise AssertionError(f'{root.name}: unexpected build errors:\n{result.stderr}')
    for code, fqn, library, snippet in wanted:
        link = compiled[code, fqn]
        fields = query(link)
        expected = {'template': 'unsupported-api.yml', 'fqn': fqn, 'library': library,
                    'uf-code': code, 'snippet': snippet}
        if set(fields) != set(expected) | {'title'} or any(fields[key] != value for key, value in expected.items()):
            raise AssertionError(f'{root.name}: expected {expected}, got {fields}')
        if len(link) > 2000:
            raise AssertionError(f'{root.name}: issue URL exceeds the limit')
        status = subprocess.check_output(['curl', '-LsS', '--max-time', '40', '-o', '/dev/null',
                                          '-w', '%{http_code}', link], text=True)
        if status != '200':
            raise AssertionError(f'{root.name}: HTTP {status}: {link}')
        print(f'{root.name}: HTTP {status}: {code} {fqn} [{library}] {snippet!r}', flush=True)


def app(cli, ref, work, pin):
    name, release, revision, main, boot_version = pin
    root = work / name
    root.mkdir()
    archive = subprocess.check_output(['git', '-C', ref / name, 'archive', revision])
    subprocess.run(['tar', '-x', '-C', root], input=archive, check=True)
    file, = (root / 'src/main/java').rglob(main + '.java')
    line = '        SpringApplication.getShutdownHandlers(); // issue-link probe'
    changed, count = re.subn(r'(public static void main\([^\n]+\) \{\n)',
                              lambda match: match[0] + line + '\n', file.read_text())
    if count != 1:
        raise AssertionError(f'{file}: no single main insertion point')
    file.write_text(changed)
    verify(cli, root, [('UF0001', 'org.springframework.boot.SpringApplication#getShutdownHandlers()',
                        f'org.springframework.boot:spring-boot:{boot_version}', line)],
           ['--java-release', str(release)])


def scratch(cli, work):
    root = work / 'scratch'
    src = root / 'src/main/java'
    src.mkdir(parents=True)
    lines = ['class Launch { static native int foreign();',
             ' public static void main(String[] a) { System.gc(); } }']
    (src / 'Launch.java').write_text('\n'.join(lines))
    verify(cli, root, [('UF0001', 'java.lang.System#gc()', 'Java 17', lines[1]),
                       ('UF0002', 'native method', 'application', lines[0])])


def adapters(cli, work, target, selected):
    repo = Path(__file__).resolve().parents[3]
    build = work / 'adapter-classpath'
    build.mkdir()
    harness = repo / 'difftest/minimvc'
    shutil.copytree(harness / '.mvn', build / '.mvn')
    shutil.copy2(harness / 'mvnw', build)
    shutil.copy2(repo / 'crates/ultrafast-boot/tests/java/servlet/pom.xml', build / 'pom.xml')
    cp = build / 'cp.txt'
    subprocess.run(['./mvnw', '-B', '-q', 'dependency:build-classpath', '-DincludeScope=runtime',
                    f'-Dmdep.outputFile={cp}'], cwd=build, check=True, timeout=180)
    jars = cp.read_text().strip().split(os.pathsep)
    jar_path = lambda artifact: next(Path(p) for p in jars if Path(p).name.startswith(artifact + '-'))
    coordinates = lambda group, artifact: f'{group}:{artifact}:{jar_path(artifact).parent.name}'

    def prepare(name, java, body, resources=None):
        root = work / name
        source = root / 'src/main/java'
        source.mkdir(parents=True)
        (source / java).write_text(body)
        if resources:
            folder = root / 'src/main/resources'
            folder.mkdir(parents=True)
            for filename, contents in resources.items():
                (folder / filename).write_text(contents)
        return root

    cfg = ('spring.main.banner-mode=off\nspring.datasource.url=jdbc:h2:mem:issue-links\n'
           'spring.jpa.hibernate.ddl-auto=none\nspring.jpa.open-in-view=false\n'
           'spring.sql.init.mode=always\n')
    fixtures = repo / 'crates/ultrafast-data-jpa/tests/associations'
    clinic = (fixtures / 'Clinic.java').read_text()
    schemas = {name: (fixtures / name).read_text() for name in ('schema.sql', 'data.sql')}
    sql = 'CREATE SEQUENCE issue_link_probe;'
    jdbc = prepare('jdbc', 'Clinic.java', clinic, {
        **schemas, 'application.properties': cfg, 'schema.sql': '-- probe\n' + sql + '\n',
    })
    location = '@JoinColumn(name = "type_id")'
    replaced = '@JoinColumn(name = "type_id", referencedColumnName = "name")'
    jpa_source = clinic.replace(location, replaced)
    if jpa_source == clinic:
        raise AssertionError('The JPA fixture no longer has its simple to-one join')
    jpa = prepare('jpa', 'Clinic.java', jpa_source, {**schemas, 'application.properties': cfg})
    jpa_line, = [line for line in jpa_source.splitlines() if replaced in line]
    oxm_line = '    @XmlElement public String value;'
    oxm = prepare('oxm', 'Launch.java', 'import jakarta.xml.bind.annotation.XmlElement;\n'
                  'public class Launch {\n' + oxm_line + '\n    public static void main(String[] args) {}\n}\n')
    jackson_body = (repo / 'crates/ultrafast-jackson/tests/java/unsupported/UnsupportedGolden.java').read_text()
    # Isolate the rejected annotation on the first line of this declaration.
    jackson_body = jackson_body.replace('@JsonTypeName("visible")\n', '')
    jackson_line, = [line for line in jackson_body.splitlines() if line.startswith('@JsonTypeInfo(')]
    jackson = prepare('jackson', 'UnsupportedGolden.java', jackson_body)
    formatter_line = 'class NoMount implements Formatter<String> {'
    formatter_class = prepare('context', 'Launch.java', '''import java.util.Locale;
import org.springframework.format.Formatter;
import org.springframework.boot.SpringApplication;
import org.springframework.boot.autoconfigure.SpringBootApplication;
@SpringBootApplication
public class Launch {
    public static void main(String[] args) { SpringApplication.run(Launch.class, args); }
}
''' + formatter_line + '''
    public String parse(String text, Locale locale) { return text; }
    public String print(String text, Locale locale) { return text; }
}
''')
    no_servlet = build / 'cp-no-servlet.txt'
    no_servlet.write_text(os.pathsep.join(p for p in jars if not Path(p).name.startswith(
        ('tomcat-embed-core-', 'spring-data-jpa-'))))
    if not selected or 'rust-macro' in selected:
        rust_macro(repo, work)
    os.environ['CARGO_TARGET_DIR'] = str(target.resolve())
    cases = [
        (jpa, cp, ('UF0202', 'jakarta.persistence.JoinColumn', coordinates('jakarta.persistence', 'jakarta.persistence-api'), jpa_line)),
        (jdbc, cp, ('UF0300', 'org.h2.Driver', coordinates('com.h2database', 'h2'), sql)),
        (oxm, cp, ('UF0001', 'jakarta.xml.bind.annotation.XmlElement', coordinates('jakarta.xml.bind', 'jakarta.xml.bind-api'), oxm_line)),
        (jackson, cp, ('UF0001', 'com.fasterxml.jackson.annotation.JsonTypeInfo', coordinates('com.fasterxml.jackson.core', 'jackson-annotations'), jackson_line)),
        (formatter_class, no_servlet, ('UF0001', 'org.springframework.format.Formatter', coordinates('org.springframework', 'spring-context'), formatter_line)),
    ]
    failures = []
    for app_root, classpath, row in cases:
        if selected and app_root.name not in selected:
            continue
        try:
            verify(cli, app_root, [row], ['--classpath', str(classpath)])
        except (AssertionError, subprocess.SubprocessError) as error:
            failures.append(error)
    if failures:
        raise ExceptionGroup('Issue URL adapter checks failed', failures)


def rust_macro(repo, work):
    root = work / 'rust-macro'
    src = root / 'src'
    src.mkdir(parents=True)
    (root / 'Cargo.toml').write_text(f"""[package]
name = "issue-link-macro-probe"
version = "0.0.0"
edition = "2024"
[dependencies]
ultrafast-security-macros = {{ path = '{repo / 'crates/ultrafast-security-macros'}' }}
""")
    line = '#[ultrafast_security_macros::pre_authorize("@authz.allowed()")]'
    (src / 'lib.rs').write_text(line + '\nfn action() {}\n')
    result = subprocess.run(['cargo', 'check', '--offline', '--target-dir', repo / 'target'],
                            cwd=root, capture_output=True, text=True, timeout=180)
    if 'at src/lib.rs:1' not in result.stderr:
        raise AssertionError(result.stderr)
    verify_result(root, result, [('UF0103', 'org.springframework.security.access.prepost.PreAuthorize',
                                  'application', line)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--ref-dir', type=Path,
                        help='directory containing the two local pinned upstream git repositories')
    parser.add_argument('--cli', type=Path, default=Path('target/debug/ultrafast'))
    parser.add_argument('--adapters-only', action='store_true')
    parser.add_argument('--family', action='append', choices=['jpa', 'jdbc', 'oxm', 'jackson', 'context', 'rust-macro'],
                        help='repeat to run only selected adapter fixtures')
    parser.add_argument('--target-dir', type=Path, default=Path('target/ultrafast-gen'))
    args = parser.parse_args()
    if not args.adapters_only and not args.ref_dir:
        parser.error('--ref-dir is required for pinned app checks')
    with tempfile.TemporaryDirectory(prefix='ultrafast-issue-oracle-') as directory:
        work = Path(directory)
        cli = args.cli.resolve(strict=True)
        if args.adapters_only:
            adapters(cli, work, args.target_dir, args.family)
            return
        with ThreadPoolExecutor(max_workers=3) as pool:
            tasks = [pool.submit(scratch, cli, work),
                     *(pool.submit(app, cli, args.ref_dir, work, pin) for pin in PINS)]
            for task in tasks:
                task.result()


if __name__ == '__main__':
    main()
