// STOMP e2e for examples/chat with @stomp/stompjs.
// Usage: node stomp-e2e.mjs [ws://127.0.0.1:8080/ws]   (or CHAT_WS_URL=...)
// Two clients connect over STOMP 1.2, subscribe to /topic/room.general, one SENDs to
// /app/chat/general and both must receive the broadcast; /app/rooms (@SubscribeMapping)
// must answer the subscriber. Exits 0 on success, 1 on failure or after 15 s.
import { createRequire } from 'node:module';
import path from 'node:path';

// `npm install` puts @stomp/stompjs next to this file; `npx -p @stomp/stompjs` puts it in a
// temporary node_modules whose .bin directory is on PATH. Try both.
async function loadStomp() {
  try {
    return await import('@stomp/stompjs');
  } catch {
    for (const dir of (process.env.PATH ?? '').split(path.delimiter)) {
      if (dir.endsWith(path.join('node_modules', '.bin'))) {
        try {
          return createRequire(path.join(dir, '..', 'noop.js'))('@stomp/stompjs');
        } catch {}
      }
    }
    throw new Error('@stomp/stompjs not found: run `npm install` here or use `npx -p @stomp/stompjs`');
  }
}
const { Client } = await loadStomp();

const url = process.argv[2] ?? process.env.CHAT_WS_URL ?? 'ws://127.0.0.1:8080/ws';
const timer = setTimeout(() => fail('timed out after 15s'), 15000);

function fail(msg) {
  console.error(`stomp-e2e: FAIL ${msg}`);
  process.exit(1);
}

function client(name) {
  return new Promise((resolve, reject) => {
    const c = new Client({
      brokerURL: url,
      reconnectDelay: 0,
      heartbeatIncoming: 0,
      heartbeatOutgoing: 0,
      debug: () => {},
    });
    c.onConnect = (frame) => resolve({ c, frame });
    c.onStompError = (f) => reject(new Error(`${name}: STOMP ERROR ${f.headers.message}`));
    c.onWebSocketError = () => reject(new Error(`${name}: WebSocket error connecting to ${url}`));
    c.activate();
  });
}

function nextMessage(c, destination) {
  return new Promise((resolve) => {
    const sub = c.subscribe(destination, (m) => {
      sub.unsubscribe();
      resolve(m);
    });
  });
}

try {
  const [alice, bob] = await Promise.all([client('alice'), client('bob')]);
  if (alice.frame.headers.version !== '1.2') fail(`version ${alice.frame.headers.version}`);

  const rooms = await nextMessage(alice.c, '/app/rooms');
  const list = JSON.parse(rooms.body);
  if (!list.includes('general')) fail(`rooms ${rooms.body}`);

  const gotAlice = nextMessage(alice.c, '/topic/room.general');
  const gotBob = nextMessage(bob.c, '/topic/room.general');
  await new Promise((r) => setTimeout(r, 200));
  alice.c.publish({
    destination: '/app/chat/general',
    body: JSON.stringify({ from: 'alice', text: 'hello from stompjs' }),
    headers: { 'content-type': 'application/json' },
  });
  for (const m of await Promise.all([gotAlice, gotBob])) {
    const v = JSON.parse(m.body);
    if (v.from !== 'alice' || v.text !== 'hello from stompjs' || v.room !== 'general') {
      fail(`unexpected broadcast ${m.body}`);
    }
    if (m.headers.destination !== '/topic/room.general') fail(`destination ${m.headers.destination}`);
  }
  await Promise.all([alice.c.deactivate(), bob.c.deactivate()]);
  clearTimeout(timer);
  console.log(`stomp-e2e: OK (${url}: CONNECTED 1.2, @SubscribeMapping reply, broadcast to 2 subscribers)`);
  process.exit(0);
} catch (e) {
  fail(e.message);
}
