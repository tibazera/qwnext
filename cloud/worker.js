// What a player agreed to send: the hardware and how fast the game ran. Nothing says who they are, and the address is not kept.
// POST /v1/report {id, ...FIELDS}   POST /v1/forget {id}   GET /results (any user name, password RESULTS_KEY)
const TEXT = { version: 20, os: 40, cpu: 80, gpu: 80, preset: 32, map: 64 };
const NUMBER = { ram: 1 << 24, width: 16384, height: 16384, scale: 400, cap: 100000, vsync: 2, seconds: 86400, fps: 100000, low: 100000 };
const COLUMNS = [...Object.keys(TEXT), ...Object.keys(NUMBER)];
const MAX_BODY = 2048, PER_DAY = 40;

// The report with only what we know and in range, or null.
export function clean(r) {
  if (!r || typeof r !== 'object' || !/^[0-9a-f]{32}$/.test(r.id)) return null;
  const out = { id: r.id };
  for (const [k, max] of Object.entries(TEXT)) {
    if (typeof r[k] !== 'string' || r[k].length > max || /[^\x20-\x7e]/.test(r[k])) return null;
    out[k] = r[k].trim();
  }
  for (const [k, max] of Object.entries(NUMBER)) {
    if (!Number.isInteger(r[k]) || r[k] < 0 || r[k] > max) return null;
    out[k] = r[k];
  }
  return out.fps > 0 && out.seconds >= 30 ? out : null;
}

const say = (status, body, headers = {}) => new Response(body, { status, headers: { 'Cache-Control': 'no-store', 'X-Content-Type-Options': 'nosniff', ...headers } });
const json = (status, body) => say(status, JSON.stringify(body), { 'Content-Type': 'application/json' });
const html = (v) => String(v ?? '').replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
const digest = async (s) => new Uint8Array(await crypto.subtle.digest('SHA-256', new TextEncoder().encode(s)));

async function owner(request, env) {
  if (!env.RESULTS_KEY) return false;
  let given = '';
  try { given = atob((request.headers.get('Authorization') || '').replace(/^Basic /, '')); } catch { return false; }
  const [a, b] = await Promise.all([digest(given.slice(given.indexOf(':') + 1)), digest(env.RESULTS_KEY)]);
  return a.reduce((d, x, i) => d | (x ^ b[i]), 0) === 0;
}

// The body, read no further than the limit.
async function bodyOf(request) {
  let text = '', size = 0;
  const decoder = new TextDecoder();
  for await (const part of request.body ?? []) {
    if ((size += part.length) > MAX_BODY) return null;
    text += decoder.decode(part, { stream: true });
  }
  try { return JSON.parse(text); } catch { return null; }
}

async function results(env) {
  const since = new Date(Date.now() - 90 * 864e5).toISOString().slice(0, 10);
  const by = (what) => `SELECT ${what} AS what, COUNT(DISTINCT id) AS players, COUNT(*) AS reports, CAST(SUM(fps * seconds) / SUM(seconds) AS INTEGER) AS fps, CAST(AVG(low) AS INTEGER) AS low
    FROM reports WHERE day >= ?1 GROUP BY 1 ORDER BY players DESC, reports DESC LIMIT 50`;
  const views = { 'Graphics card': 'gpu', Processor: 'cpu', Resolution: "width || 'x' || height", Preset: 'preset', Version: 'version', System: 'os', Map: 'map' };
  const found = await env.DB.batch(Object.values(views).map((v) => env.DB.prepare(by(v)).bind(since)));
  const tables = Object.keys(views).map((name, i) => `<h2>${name}</h2><table><tr><th>${name}<th>Players<th>Reports<th>fps<th>1% low</tr>${
    found[i].results.map((r) => `<tr><td>${html(r.what)}<td>${r.players}<td>${r.reports}<td>${r.fps}<td>${r.low}</tr>`).join('')}</table>`).join('');
  return say(200, `<!doctype html><html lang="en"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>QWNext results</title>
<style>body{font:15px system-ui;max-width:900px;margin:2em auto;padding:0 1em;background:#111;color:#ddd}table{width:100%;border-collapse:collapse}td,th{padding:.35em .6em;border-bottom:1px solid #333;text-align:right}td:first-child,th:first-child{text-align:left}</style>
<h1>QWNext, last 90 days</h1>${tables}</html>`, { 'Content-Type': 'text/html; charset=utf-8', 'Content-Security-Policy': "default-src 'none'; style-src 'unsafe-inline'" });
}

export default {
  async fetch(request, env) {
    const path = new URL(request.url).pathname;
    const known = { '/v1/report': 'POST', '/v1/forget': 'POST', '/results': 'GET' }[path];
    if (known !== request.method) return json(known ? 405 : 404, {});
    if (!(await env.LIMIT.limit({ key: request.headers.get('CF-Connecting-IP') || '-' })).success) return json(429, {});
    if (path === '/results') return (await owner(request, env)) ? results(env) : say(401, 'Password needed', { 'WWW-Authenticate': 'Basic realm="QWNext"' });

    const asked = await bodyOf(request);
    if (path === '/v1/forget') {
      if (!/^[0-9a-f]{32}$/.test(asked?.id)) return json(400, {});
      const gone = await env.DB.prepare('DELETE FROM reports WHERE id = ?').bind(asked.id).run();
      return json(200, { gone: gone.meta.changes });
    }
    const r = clean(asked);
    if (!r) return json(400, {});
    const day = new Date().toISOString().slice(0, 10);
    const done = await env.DB.prepare(`INSERT INTO reports (day, id, ${COLUMNS.join(', ')}) SELECT ?, ?, ${COLUMNS.map(() => '?').join(', ')}
      WHERE (SELECT COUNT(*) FROM reports WHERE id = ? AND day = ?) < ${PER_DAY}`).bind(day, r.id, ...COLUMNS.map((c) => r[c]), r.id, day).run();
    return done.meta.changes ? json(200, {}) : json(429, {});
  },
};
