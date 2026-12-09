#!/usr/bin/env python3
"""Live Java/Rust PetClinic Actuator differential subset (no generated mocks)."""
import contextlib
import json
import os
from pathlib import Path
import re
import signal
import socket
import subprocess
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

ROOT = Path(__file__).resolve().parents[2]
SCRATCH = Path.home() / '.hermes/profiles/omh-tui/cache/scratch'
REF = Path(os.environ.get('PETCLINIC_REF', ROOT.parent / 'spring-ultrafast-ref/spring-petclinic'))
PIN = '1a87d2987d2cb7bd4247859db286b068cad1c40c'
ENDPOINTS = 'health,info,mappings'
CONFIG = [f'--management.endpoints.web.exposure.include={ENDPOINTS}',
          '--management.endpoint.health.probes.enabled=true', '--server.address=127.0.0.1']


def port():
    with socket.socket() as sock:
        sock.bind(('127.0.0.1', 0))
        return sock.getsockname()[1]


@contextlib.contextmanager
def service(cmd, cwd, env, log):
    with log.open('wb') as out:
        process = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=out, stderr=out, start_new_session=True)
        try:
            yield process
        finally:
            try:
                os.killpg(process.pid, signal.SIGTERM)
                process.wait(timeout=10)
            except ProcessLookupError:
                pass
            except subprocess.TimeoutExpired:
                os.killpg(process.pid, signal.SIGKILL)
                process.wait()


def read(port_number, endpoint):
    with urllib.request.urlopen(f'http://127.0.0.1:{port_number}/actuator/{endpoint}', timeout=4) as reply:
        if reply.status != 200 or 'json' not in reply.headers.get_content_type():
            raise AssertionError(f'{endpoint}: HTTP {reply.status}, {reply.headers.get_content_type()}')
        return json.load(reply)


def wait(process, port_number, label):
    deadline = time.monotonic() + 120
    while time.monotonic() < deadline and process.poll() is None:
        try:
            if read(port_number, 'health')['status'] == 'UP':
                return
        except (OSError, urllib.error.HTTPError):
            time.sleep(.25)
    raise RuntimeError(f'{label} did not become healthy (exit={process.poll()})')


def compare(java_port, rust_port):
    for endpoint in ['health', 'info']:
        java, rust = read(java_port, endpoint), read(rust_port, endpoint)
        assert java and java == rust, (endpoint, java, rust)
        print(f'{endpoint}: identical ({", ".join(sorted(java))})', flush=True)
    java, rust = read(java_port, 'mappings'), read(rust_port, 'mappings')
    assert set(java) == set(rust) == {'contexts'}
    assert set(java['contexts']) == set(rust['contexts']) == {'application'}
    java = java['contexts']['application']['mappings']
    rust = rust['contexts']['application']['mappings']
    assert set(java) == set(rust) == {'dispatcherServlets', 'servletFilters', 'servlets'}
    assert set(java['dispatcherServlets']) == set(rust['dispatcherServlets']) == {'dispatcherServlet'}
    for path in ['/vets.html', '/vets']:
        def mapping(doc):
            return next(item for item in doc['dispatcherServlets']['dispatcherServlet']
                        if path in item.get('details', {}).get('requestMappingConditions', {}).get('patterns', []))
        j, r = mapping(java), mapping(rust)
        assert set(j) == set(r) == {'details', 'handler', 'predicate'}
        j, r = [item['details']['requestMappingConditions'] for item in [j, r]]
        assert set(j) == set(r) == {'consumes', 'headers', 'methods', 'params', 'patterns', 'produces'}
        assert j['methods'] == r['methods'] == ['GET']
    print('mappings: identical context, servlet and request-condition keys; /vets and /vets.html match GET', flush=True)


def main():
    working = Path(tempfile.mkdtemp(prefix='su-actuator-diff-', dir=SCRATCH))
    print(f'Live comparison logs: {working}', flush=True)
    java_repo = working / 'java'
    subprocess.run(['git', 'clone', '-q', '--shared', '--no-checkout', str(REF), str(java_repo)], check=True)
    subprocess.run(['git', 'checkout', '-q', '--detach', PIN], cwd=java_repo, check=True)
    env = {**os.environ, 'JAVA_HOME': os.environ.get('JAVA_HOME', '/opt/homebrew/opt/openjdk'),
           'CARGO_INCREMENTAL': '0', 'CARGO_BUILD_JOBS': '3', 'TMPDIR': str(SCRATCH)}
    free_kib = int(subprocess.check_output(['df', '-Pk', str(ROOT)], text=True).splitlines()[-1].split()[3])
    if free_kib < 4 * 1024 * 1024:
        raise RuntimeError('BLOCKED-BY-HOST: disk under 4 GiB free')
    with (working / 'cargo.log').open('w') as out:
        subprocess.run(['cargo', 'build', '--locked', '-p', 'ultrafast-actuator', '--example', 'petclinic_actuator'],
                       cwd=ROOT, env=env, stdout=out, stderr=out, check=True)
    java_port, rust_port = port(), port()
    while java_port == rust_port:
        rust_port = port()
    database = f'uf_actuator_{uuid.uuid4().hex}'
    default = re.search(r'^pub const DEFAULT_URL: &str = "([^"]+)";',
                        (ROOT / 'crates/ultrafast-jdbc/src/datasource.rs').read_text(), re.M)
    if default is None:
        raise RuntimeError('could not locate the default PostgreSQL URL')
    admin = urllib.parse.urlsplit(os.environ.get('DATABASE_URL', default.group(1)))
    psql = os.environ.get('PSQL', '/opt/homebrew/opt/postgresql@17/bin/psql')
    pg_env = dict(env, PGHOST=admin.hostname or 'localhost', PGPORT=str(admin.port or 5432),
                  PGUSER=urllib.parse.unquote(admin.username or 'postgres'),
                  PGPASSWORD=urllib.parse.unquote(admin.password or ''))
    def ddl(command):
        subprocess.run([psql, '-Xq', '-v', 'ON_ERROR_STOP=1', '-d', 'postgres', '-c', command],
                       env=pg_env, check=True)
    ddl(f'CREATE DATABASE {database}')
    try:
        java = ['./mvnw', '-B', '-q', '-Dcheckstyle.skip=true', '-Dspring-javaformat.skip=true', '-Djacoco.skip=true',
                'spring-boot:run', f'-Dspring-boot.run.arguments=--server.port={java_port} ' + ' '.join(CONFIG) +
                ' --spring.devtools.restart.enabled=false --spring.devtools.add-properties=false']
        with service(java, java_repo, env, working / 'java.log') as jvm:
            wait(jvm, java_port, 'Java PetClinic')
            rust = [ROOT / 'target/debug/examples/petclinic_actuator', f'--server.port={rust_port}', *CONFIG]
            rust_env = dict(env, DATABASE_URL=admin._replace(path=f'/{database}').geturl(),
                            PETCLINIC_METADATA_DIR=str(java_repo / 'target/classes'))
            with service(rust, ROOT / 'apps/petclinic', rust_env, working / 'rust.log') as native:
                wait(native, rust_port, 'Rust PetClinic')
                compare(java_port, rust_port)
    finally:
        ddl(f'DROP DATABASE {database} WITH (FORCE)')


if __name__ == '__main__':
    main()
