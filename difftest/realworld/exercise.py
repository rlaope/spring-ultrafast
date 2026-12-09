#!/usr/bin/env python3
"""Run the ordered extra RealWorld cases (one independent client per side)."""
import argparse
from datetime import datetime, timedelta
import http.client
from http.cookies import SimpleCookie
import json
from pathlib import Path
import re
from urllib.parse import urlencode

from compare import jwt, response

AUDIT_CASES = {'create first Alice article', 'get first slug', 'update article as owner'}
AUDIT_INSTANT = re.compile(r'(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.(\d{1,9}))?(Z|[+-]\d\d:\d\d)')


def audit_instant(value):
    match = AUDIT_INSTANT.fullmatch(value)
    if not match:
        raise ValueError(f'invalid article audit timestamp: {value!r}')
    seconds, fraction, offset = match.groups()
    # datetime alone would silently drop the digits that distinguish rounding from truncation.
    return datetime.fromisoformat(seconds + offset.replace('Z', '+00:00')), int((fraction or '').ljust(9, '0'))


def h2_timestamp(instant):
    seconds, nanos = instant
    carry, micros = divmod((nanos + 500) // 1000, 1_000_000)
    return seconds + timedelta(seconds=carry), micros * 1000


class Trace:
    def __init__(self, port):
        self.port = port
        self.cases = []
        self.tokens = {}
        self.cookie = None
        self.errors = []
        self.audit_timestamps = {}

    def send(self, name, method, path, *, actor=None, data=None, more=None, status=None, session=False):
        headers = {'Accept': 'application/json'}
        if data is not None:
            headers['Content-Type'] = 'application/json'
        if actor is not None:
            headers['Authorization'] = 'Token ' + self.tokens[actor]
        if session and self.cookie:
            headers['Cookie'] = 'JSESSIONID=' + self.cookie
        headers.update(more or {})
        payload = json.dumps(data, ensure_ascii=False).encode() if data is not None else None
        conn = http.client.HTTPConnection('127.0.0.1', self.port, timeout=10)
        try:
            conn.request(method, path, body=payload, headers=headers)
            res = conn.getresponse()
            pairs = res.getheaders()
            raw = res.read()
        finally:
            conn.close()
        sent = dict(headers)
        if actor is not None:
            sent['Authorization'] = 'Token ' + jwt(self.tokens[actor])
        if 'Cookie' in sent:
            sent['Cookie'] = 'JSESSIONID=<session>'
        self.cases.append({'name': name, 'request': {'method': method, 'path': path,
                                                    'headers': sent, 'body': data},
                           'response': response(res.status, pairs, raw)})
        if session:
            for key, value in pairs:
                if key.lower() == 'set-cookie':
                    cookie = SimpleCookie(value)
                    if 'JSESSIONID' in cookie:
                        self.cookie = cookie['JSESSIONID'].value
        if status is not None and res.status != status:
            self.errors.append(f'{name}: expected status {status}, got {res.status}')
        if res.getheader('Content-Type', '').startswith('application/json'):
            result = json.loads(raw)
            if name in AUDIT_CASES and res.status == 200:
                self.audit_timestamps[name] = {
                    field: result['article'][field] for field in ('createdAt', 'updatedAt')
                }
            return result
        return None

    def sign_in(self, label, user, path, data):
        result = self.send(label, 'POST', path, status=200, data={'user': data})
        token = (result or {}).get('user', {}).get('token')
        if not isinstance(token, str) or token == jwt(token):
            raise ValueError(f'{label}: did not get a valid JWT to use for later requests')
        self.tokens[user] = token

    def check(self, label, predicate):
        if not predicate:
            self.errors.append(label)


def cases(trace):
    hit = trace.send
    alice = 'trace-alice'
    bob = 'trace-bob'

    def email(user):
        return f'{user}@example.test'

    password = 'conduit-trace-password'
    article = {'title': 'Trace First', 'description': 'First description',
               'body': 'First body', 'tagList': ['trace-blue']}
    first = '/articles/trace-first'
    second = '/articles/trace-second'
    missing = '/articles/trace-missing'

    hit('anonymous current user', 'GET', '/user', status=403)
    hit('anonymous browser request saves session', 'GET', '/user', session=True,
        more={'Accept': 'text/html'}, status=403)
    trace.check('browser denial did not issue a JSESSIONID', bool(trace.cookie))
    hit('saved request replay stays anonymous', 'GET', '/user?continue', session=True,
        more={'Accept': 'text/html'}, status=403)
    hit('anonymous update user', 'PUT', '/user', data={'user': {'bio': 'forbidden'}}, status=403)
    hit('anonymous create article', 'POST', '/articles', data={'article': article}, status=403)
    hit('anonymous favorite', 'POST', first + '/favorite', status=403)
    hit('anonymous unfollow', 'DELETE', f'/profiles/{bob}/follow', status=403)
    hit('unknown secured route anonymous', 'GET', '/trace-missing', status=403)
    hit('Bearer prefix is not accepted', 'GET', '/user', more={'Authorization': 'Bearer invalid'}, status=403)
    hit('malformed Token credential', 'GET', '/user', more={'Authorization': 'Token invalid'}, status=403)
    hit('allowed CORS preflight', 'OPTIONS', '/user', more={
        'Origin': 'http://localhost:3000', 'Access-Control-Request-Method': 'PUT',
        'Access-Control-Request-Headers': 'authorization,content-type'}, status=200)
    hit('foreign CORS preflight', 'OPTIONS', '/user', more={
        'Origin': 'https://foreign.example.test', 'Access-Control-Request-Method': 'PUT'}, status=403)
    hit('public missing article', 'GET', missing, status=404)
    hit('public missing profile', 'GET', '/profiles/trace-missing', status=404)
    hit('unknown login', 'POST', '/users/login', data={'user': {
        'email': email(alice), 'password': password}}, status=404)
    hit('unwrapped signup payload', 'POST', '/users', data={'username': alice}, status=403)
    hit('blank signup username', 'POST', '/users', data={'user': {
        'email': email(alice), 'username': '  ', 'password': password}}, status=403)
    hit('blank signup password', 'POST', '/users', data={'user': {
        'email': email(alice), 'username': alice, 'password': ''}}, status=403)
    hit('invalid login email', 'POST', '/users/login', data={'user': {
        'email': 'not-an-email', 'password': password}}, status=403)
    hit('blank login password', 'POST', '/users/login', data={'user': {
        'email': email(alice), 'password': ''}}, status=403)

    for user in (alice, bob):
        trace.sign_in(f'register {user}', user, '/users',
                      {'username': user, 'email': email(user), 'password': password})
    hit('wrong password on existing account', 'POST', '/users/login', data={'user': {
        'email': email(alice), 'password': 'wrong-password'}}, status=404)
    trace.sign_in('login Alice', alice, '/users/login', {'email': email(alice), 'password': password})
    for user in (alice, bob):
        current = hit(f'current user really is {user}', 'GET', '/user', actor=user, status=200)
        trace.check(f'{user} identity or credential changed', bool(current)
                    and current['user']['username'] == user
                    and current['user']['token'] == trace.tokens[user])
    hit('authenticated unknown route', 'GET', '/trace-missing', actor=alice, status=403)
    hit('authenticated missing article', 'GET', missing, actor=alice, status=404)
    hit('authenticated invalid article, blank title', 'POST', '/articles', actor=alice,
        data={'article': {**article, 'title': ''}}, status=403)
    hit('authenticated invalid article, blank description', 'POST', '/articles', actor=alice,
        data={'article': {**article, 'description': ''}}, status=403)
    hit('authenticated invalid article, blank body', 'POST', '/articles', actor=alice,
        data={'article': {**article, 'body': ' '}}, status=403)
    hit('authenticated invalid article, missing tagList', 'POST', '/articles', actor=alice,
        data={'article': {k: v for k, v in article.items() if k != 'tagList'}}, status=403)
    hit('authenticated invalid article, tagList is not an array', 'POST', '/articles', actor=alice,
        data={'article': {**article, 'tagList': {'tag': 'trace-blue'}}}, status=403)
    created = hit('create first Alice article', 'POST', '/articles', actor=alice, status=200,
                  data={'article': article})
    hit('create second Alice article', 'POST', '/articles', actor=alice, status=200,
        data={'article': {**article, 'title': 'Trace Second'}})
    hit('create Bob article', 'POST', '/articles', actor=bob, status=200,
        data={'article': {**article, 'title': 'Trace Third', 'tagList': ['trace-red']}})
    persisted = hit('get first slug', 'GET', first, status=200)
    revised = hit('update article as owner', 'PUT', first, actor=alice, status=200,
                  data={'article': {'description': 'Revised by Alice'}})
    if created and persisted and revised:
        posted, stored, updated = (result['article'] for result in (created, persisted, revised))
        trace.check('article audit fields did not round to H2 storage precision on reload',
                    all(h2_timestamp(audit_instant(posted[field])) == audit_instant(stored[field])
                        for field in ('createdAt', 'updatedAt')))
        trace.check('article audit fields did not preserve creation and update in order',
                    audit_instant(stored['createdAt']) == audit_instant(updated['createdAt']) and
                    audit_instant(updated['updatedAt']) >= audit_instant(stored['updatedAt']))
    hit('cannot update Alice article as Bob', 'PUT', first, actor=bob,
        data={'article': {'description': 'Not authorized'}}, status=403)
    hit('read first article after denied change', 'GET', first, status=200)

    for label, query in [
        ('first page', [('limit', 1), ('offset', 0)]),
        ('second page', [('limit', 1), ('offset', 1)]),
        ('third page', [('limit', 1), ('offset', 2)]),
        ('beyond end', [('limit', 1), ('offset', 50)]),
        ('two-item page', [('limit', 2), ('offset', 0)]),
        ('nonpositive limit', [('limit', 0), ('offset', 0)]),
        ('negative offset', [('limit', 1), ('offset', -1)]),
        ('nonnumeric offset', [('limit', 1), ('offset', 'NaN')]),
        ('author first page', [('author', alice), ('limit', 1), ('offset', 0)]),
        ('author second page', [('author', alice), ('limit', 1), ('offset', 1)]),
        ('blue tag second page', [('tag', 'trace-blue'), ('limit', 1), ('offset', 1)]),
        ('red tag', [('tag', 'trace-red'), ('limit', 1), ('offset', 0)]),
    ]:
        hit(label, 'GET', '/articles?' + urlencode([*query, ('sort', 'id,asc')]), status=200)
    hit('all persisted tags', 'GET', '/tags', status=200)
    hit('Bob profile anonymous', 'GET', f'/profiles/{bob}', status=200)
    hit('Alice feed before following', 'GET', '/articles/feed', actor=alice, status=200)
    followed = hit('Alice follows Bob', 'POST', f'/profiles/{bob}/follow', actor=alice, status=200)
    trace.check('follow did not set following', bool(followed) and followed['profile']['following'] is True)
    hit('Alice sees followed profile', 'GET', f'/profiles/{bob}', actor=alice, status=200)
    hit('Alice reads followed feed with page size one', 'GET', '/articles/feed?limit=1&offset=0',
        actor=alice, status=200)
    unfollowed = hit('Alice unfollows Bob', 'DELETE', f'/profiles/{bob}/follow', actor=alice, status=200)
    trace.check('unfollow did not clear following', bool(unfollowed) and unfollowed['profile']['following'] is False)
    hit('Alice feed after unfollowing', 'GET', '/articles/feed', actor=alice, status=200)
    hit('follow missing profile', 'POST', '/profiles/trace-missing/follow', actor=alice, status=404)
    hit('favorite Alice article as Bob', 'POST', first + '/favorite', actor=bob, status=200)
    hit('Bob favorites query', 'GET', '/articles?' + urlencode({'favorited': bob}), status=200)
    hit('favorite second article as Bob', 'POST', second + '/favorite', actor=bob, status=200)
    hit('Bob favorites second page', 'GET', '/articles?' + urlencode({
        'favorited': bob, 'offset': 1, 'limit': 1, 'sort': 'id,asc'}), status=200)
    hit('unfavorite Alice article as Bob', 'DELETE', first + '/favorite', actor=bob, status=200)
    hit('Bob favorites after unfavorite', 'GET', '/articles?' + urlencode({'favorited': bob}), status=200)
    hit('authenticated invalid comment, blank body', 'POST', first + '/comments', actor=alice,
        data={'comment': {'body': ' '}}, status=403)
    hit('anonymous cannot post comment', 'POST', first + '/comments',
        data={'comment': {'body': 'anonymous'}}, status=403)
    added = hit('Bob comments on Alice article', 'POST', first + '/comments', actor=bob, status=200,
                data={'comment': {'body': 'Trace comment with café'}})
    # The pinned JVM reaches LazyInitializationException on the anonymous
    # comments path; this application's security denies the error redispatch.
    hit('list article comments anonymously', 'GET', first + '/comments', status=403)
    if not added:
        raise ValueError('cannot replay the comment id from the creation response')
    comment = first + '/comments/' + str(added['comment']['id'])
    hit('Bob cannot delete his comment on another author article', 'DELETE', comment, actor=bob, status=403)
    hit('Alice cannot delete another author comment', 'DELETE', comment, actor=alice, status=403)
    hit('list article comments anonymously after denials', 'GET', first + '/comments', status=403)
    owned = hit('Alice comments on her own article', 'POST', first + '/comments', actor=alice, status=200,
                data={'comment': {'body': 'Author comment'}})
    if not owned:
        raise ValueError('cannot replay the author comment id from the creation response')
    own_comment = first + '/comments/' + str(owned['comment']['id'])
    hit('Alice deletes her own comment on her article', 'DELETE', own_comment, actor=alice, status=200)
    hit('delete article as its owner', 'DELETE', second, actor=alice, status=204)
    hit('get deleted article', 'GET', second, status=404)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('port', type=int)
    parser.add_argument('report', type=Path)
    args = parser.parse_args()
    trace = Trace(args.port)
    try:
        cases(trace)
    finally:
        args.report.write_text(json.dumps(trace.cases, indent=2) + '\n')
        args.report.with_name('audit-timestamps.json').write_text(
            json.dumps(trace.audit_timestamps, indent=2) + '\n')
    for error in trace.errors:
        print(f'Extra case expectation failed: {error}', flush=True)
    print(f'{args.report.parent.name} extra HTTP: {len(trace.cases)} responses, {len(trace.errors)} expectation failures')
    return bool(trace.errors)


if __name__ == '__main__':
    raise SystemExit(main())
