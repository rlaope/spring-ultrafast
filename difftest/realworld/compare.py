#!/usr/bin/env python3
"""Compare actual Newman executions and a second ordered HTTP trace."""
import argparse
import base64
import binascii
from collections import defaultdict
from datetime import datetime
from difflib import unified_diff
from email.utils import parsedate_to_datetime
import json
from pathlib import Path
import re


JWT = re.compile(r'[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+')
ISO = re.compile(r'\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d{1,9})?(Z|[+-][0-2]\d:[0-5]\d)')
COOKIE = re.compile(r'JSESSIONID=[A-Za-z0-9_-]+(?=;|$)')
# HTTP representation framing and hop-by-hop transport are not app semantics.
FRAMING = {'connection', 'keep-alive', 'transfer-encoding', 'content-length'}
TOKEN = re.compile(r'"(?:[^"\\]|\\.)*"|[{}\[\],:]|[^{}\[\],:"\s]+')


def jwt(value):
    """Compare the base64url header and stable claims, not expiry/signature bytes."""
    if not isinstance(value, str) or not JWT.fullmatch(value):
        return value
    header, claims, signature = value.split('.')
    try:
        parts = [base64.urlsafe_b64decode(part + '=' * (-len(part) % 4))
                 for part in (header, claims, signature)]
        decoded_header, decoded_claims = map(json.loads, parts[:2])
    except (binascii.Error, ValueError):
        return value
    if (decoded_header != {'alg': 'HS256', 'type': 'JWT'} or len(parts[2]) != 32
            or not isinstance(decoded_claims, dict)
            or type(decoded_claims.get('iat')) is not int or decoded_claims['iat'] <= 0):
        return value
    decoded_claims['iat'] = '<expiry>'
    return '<JWT ' + header + ' ' + json.dumps(decoded_claims, sort_keys=True) + '>'


def timestamp(value):
    if not isinstance(value, str) or not (match := ISO.fullmatch(value)):
        return value
    try:
        datetime.fromisoformat(value.replace('Z', '+00:00'))
    except ValueError:
        return value
    return '<date>T<time>' + ('.<fraction>' if match[1] else '') + match[2]


def body(raw):
    """Keep the response byte-for-byte except exact, validated JSON value spans."""
    try:
        text = raw.decode('utf-8')
        parsed = json.loads(text)
    except (UnicodeDecodeError, ValueError):
        return raw

    def substitute(path, value):
        if path == ('user', 'token'):
            return jwt(value)
        if ((len(path) == 2 and path[0] in ('article', 'comment'))
                or (len(path) == 3 and path[0] in ('articles', 'comments') and isinstance(path[1], int))):
            if path[-1] in ('createdAt', 'updatedAt'):
                return timestamp(value)
        if (path == ('timestamp',) and isinstance(parsed, dict)
                and {'status', 'error', 'path'} <= parsed.keys()):
            return timestamp(value)
        return value

    tokens = iter(TOKEN.finditer(text))
    patches = []

    def visit(first, path):
        value = first[0]
        if value == '{':
            key = next(tokens)
            while key[0] != '}':
                next(tokens)  # colon
                visit(next(tokens), (*path, json.loads(key[0])))
                if next(tokens)[0] == '}':
                    break
                key = next(tokens)
        elif value == '[':
            item = next(tokens)
            index = 0
            while item[0] != ']':
                visit(item, (*path, index))
                if next(tokens)[0] == ']':
                    break
                index += 1
                item = next(tokens)
        elif value.startswith('"'):
            original = json.loads(value)
            revised = substitute(path, original)
            if revised != original:
                patches.append((first.start(), first.end(), json.dumps(revised)))

    visit(next(tokens), ())
    cursor = 0
    chunks = []
    for start, end, replacement in patches:
        chunks.extend((text[cursor:start], replacement))
        cursor = end
    return (''.join(chunks) + text[cursor:]).encode('utf-8')


def headers(pairs):
    output = defaultdict(list)
    for name, value in pairs:
        key = name.lower()
        if key in FRAMING:
            continue
        if key == 'date' and value.endswith(' GMT'):
            try:
                if parsedate_to_datetime(value):
                    value = '<HTTP-date>'
            except ValueError:
                pass
        if key == 'set-cookie':
            value = COOKIE.sub('JSESSIONID=<session>', value, count=1) if COOKIE.match(value) else value
        output[key].append(value)
    return dict(output)


def response(status, pairs, raw):
    return {'status': status, 'headers': headers(pairs), 'body': body(raw).decode('utf-8', 'surrogateescape')}


def collection(path):
    report = json.loads(path.read_text())
    run = report['run']

    def requests(items):
        for item in items:
            if 'item' in item:
                yield from requests(item['item'])
            else:
                yield item['name']

    expected = list(requests(report['collection']['item']))
    cases = []
    for execution in run['executions']:
        req = execution['request']
        res = execution.get('response')
        auth = [h['value'] for h in req.get('header', []) if h['key'].lower() == 'authorization']
        cases.append({
            'name': execution['item']['name'],
            'request': {'method': req['method'], 'url': req['url'], 'body': req.get('body'),
                        'authorization': [f'Token {jwt(v[6:])}' if v.startswith('Token ') else v for v in auth]},
            'assertions': [[a['assertion'], a.get('skipped', False), bool(a.get('error'))]
                           for a in execution.get('assertions', [])],
            'response': (response(res['code'], [(h['key'], h['value']) for h in res['header']],
                                  bytes(res.get('stream', {}).get('data', []))) if res else None),
        })
    stats = run['stats']
    good = (bool(expected) and [c['name'] for c in cases] == expected
            and stats['requests']['total'] == len(expected) and not stats['requests']['pending']
            and not stats['requests']['failed'] and not run['failures'] and not run.get('error')
            and stats['assertions']['total'] > 0 and not stats['assertions']['failed']
            and all(c['response'] is not None for c in cases))
    print(f'{path.parent.name} Newman: {len(cases)}/{len(expected)} requests, '
          f'{stats["assertions"]["total"]} assertions, {len(run["failures"])} failures')
    return cases, good


def compare(label, left, right):
    same = 0
    for i in range(max(len(left), len(right))):
        a = left[i] if i < len(left) else None
        b = right[i] if i < len(right) else None
        name = left[i]['name'] if i < len(left) else right[i]['name']
        if a == b:
            same += 1
            print(f'ok {label} {i + 1:02d} {name}')
        else:
            print(f'DIFF {label} {i + 1:02d} {name}')
            def lines(case):
                return json.dumps(case, indent=2, ensure_ascii=True, sort_keys=True).splitlines()
            print('\n'.join(unified_diff(lines(a), lines(b), 'jvm', 'peer', lineterm='')))
    total = max(len(left), len(right))
    print(f'{label}: {same}/{total} identical, {total - same} different')
    return same == total and total > 0


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('oracle', type=Path)
    parser.add_argument('peer', type=Path)
    paths = parser.parse_args()
    left, good_left = collection(paths.oracle / 'newman.json')
    right, good_right = collection(paths.peer / 'newman.json')
    newman_ok = compare('Newman', left, right)
    extra_left = json.loads((paths.oracle / 'extra.json').read_text())
    extra_right = json.loads((paths.peer / 'extra.json').read_text())
    extra_ok = compare('extra', extra_left, extra_right)
    complete = len(extra_left) == len(extra_right) >= 50
    if not complete:
        print(f'Expected at least 50 extra cases on each side, got {len(extra_left)} and {len(extra_right)}')
    return 0 if all((newman_ok, good_left, good_right, extra_ok, complete)) else 1


if __name__ == '__main__':
    raise SystemExit(main())
