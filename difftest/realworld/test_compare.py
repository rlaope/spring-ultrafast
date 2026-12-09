#!/usr/bin/env python3
import base64
import json
import unittest

from compare import body, headers


def token(name, expiry):
    def encode(data):
        return base64.urlsafe_b64encode(data).decode().rstrip('=')
    payload = json.dumps({'sub': 17, 'name': name, 'iat': expiry}).encode()
    return '.'.join(map(encode, [b'{"alg":"HS256","type":"JWT"}', payload, bytes([expiry % 256]) * 32]))


class HttpNormalization(unittest.TestCase):
    def test_token_normalization_retains_identity_and_ignores_only_valid_volatile_parts(self):
        def response(jwt):
            return body(json.dumps({'user': {'token': jwt, 'username': 'alice'}}).encode())
        left = token('alice@example.test', 1800000000)
        right = token('alice@example.test', 1800000001)
        self.assertEqual(response(left), response(right))
        self.assertNotEqual(response(left), response(token('bob@example.test', 1800000001)))
        self.assertNotEqual(response(left), response('not-a-jwt'))
        self.assertNotEqual(body(json.dumps({'token': left}).encode()),
                            body(json.dumps({'token': right}).encode()))

    def test_only_known_valid_timestamps_are_normalized(self):
        def response(stamp):
            return body(json.dumps({'articles': [{'createdAt': stamp}]}).encode())
        original = '2026-12-09T10:10:10.102+09:00'
        self.assertEqual(response(original), response('2026-12-10T10:10:10.090001+09:00'))
        self.assertNotEqual(response(original), response('2026-12-10T10:10:10.090001Z'))
        self.assertNotEqual(response(original), response('2026-02-31T10:10:10.090001+09:00'))
        self.assertNotEqual(response(original), response('2026-12-10T10:10:10+09:00'))
        self.assertNotEqual(body(json.dumps({'createdAt': original}).encode()),
                            body(json.dumps({'createdAt': '2026-12-10T10:10:10.090001+09:00'}).encode()))
        self.assertNotEqual(body(b'{"article":{"title":"A", "description":"B"}}'),
                            body(b'{"article":{"title":"A","description":"B"}}'))

    def test_application_headers_and_session_attributes_stay_observable(self):
        left = [('Date', 'Wed, 09 Dec 2026 18:33:57 GMT'),
                ('Set-Cookie', 'JSESSIONID=ABC123; Path=/; HttpOnly'), ('Vary', 'Origin')]
        right = [('Vary', 'Origin'), ('Set-Cookie', 'JSESSIONID=DEF456; Path=/; HttpOnly'),
                 ('Date', 'Wed, 09 Dec 2026 18:33:58 GMT')]
        self.assertEqual(headers(left), headers(right))
        self.assertNotEqual(headers(left), headers(right[:1] + [('Set-Cookie', 'JSESSIONID=DEF456; Path=/')]
                                                   + right[2:]))
        self.assertNotEqual(headers(left), headers(right[:2] + [('Date', 'not-a-date')]))


if __name__ == '__main__':
    unittest.main()
