// node test.mjs http://127.0.0.1:PORT KEY : asks a local service everything it should take and refuse.
import assert from 'node:assert/strict';
import { clean } from './worker.js';
const [, , site, key] = process.argv;
const id = [...crypto.getRandomValues(new Uint8Array(16))].map((b) => b.toString(16).padStart(2, '0')).join('');
const good = { id, version: '0.1.12', os: 'Windows', cpu: 'Test CPU', gpu: '<b>Test & GPU</b>', ram: 32000, width: 1920, height: 1080, scale: 100, preset: 'maximo', map: 'dm3', cap: 0, vsync: 0, seconds: 300, fps: 900, low: 600 };
assert.deepEqual(clean(good), good);
assert.equal('name' in clean({ ...good, name: 'x' }), false);
for (const bad of [null, [], 'x', {}, { ...good, id: 'x' }, { ...good, fps: '900' }, { ...good, fps: 0 }, { ...good, fps: 1.5 }, { ...good, seconds: 5 }, { ...good, gpu: 'x'.repeat(81) }, { ...good, map: 'a\nb' }, { ...good, vsync: -1 }]) assert.equal(clean(bad), null);

let asks = 0;
const ask = async (path, body, headers) => (asks++, fetch(site + path, body === undefined ? { headers } : { method: 'POST', body: typeof body === 'string' ? body : JSON.stringify(body) }));
const auth = (k) => ({ Authorization: 'Basic ' + btoa('me:' + k) });
assert.equal((await ask('/')).status, 404);
assert.equal((await ask('/v1/report')).status, 405);
assert.equal((await ask('/v1/report', good)).status, 200);
assert.equal((await ask('/v1/report', { ...good, fps: 300, seconds: 100 })).status, 200);
assert.equal((await ask('/v1/report', '{')).status, 400);
assert.equal((await ask('/v1/report', { ...good, more: 'x'.repeat(3000) })).status, 400);
assert.equal((await ask('/results')).status, 401);
assert.equal((await ask('/results', undefined, auth('wrong'))).status, 401);
const page = await (await ask('/results', undefined, auth(key))).text();
assert.ok(page.includes('&#60;b&#62;Test &#38; GPU') && !page.includes('<b>Test') && !page.includes(id));
assert.match(page, /<td>dm3<td>1<td>2<td>750<td>600/);  // weighted by time
assert.equal((await ask('/v1/forget', { id: '%' })).status, 400);
assert.deepEqual(await (await ask('/v1/forget', { id })).json(), { gone: 2 });
assert.ok(!(await (await ask('/results', undefined, auth(key))).text()).includes('Test CPU'));
let last = 0;
while (asks < 60 && last !== 429) last = (await ask('/v1/forget', { id })).status;
assert.equal(last, 429);
console.log('cloud: OK');
