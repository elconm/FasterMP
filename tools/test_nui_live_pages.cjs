// Real resource pages, unchanged, in FasterMP's shared NUI view: each loads, and
// the browser reports no script errors, failed loads or policy violations
// that the same page does not also have in a view of its own.
//   node tools/test_nui_live_pages.cjs <resources folder> [resource ...]
// Needs the WebView2 runtime and a desktop session; builds and runs the
// ignored `live_pages_load_in_the_stage` test of crates/sixm-nui-host.
const fs = require('node:fs'), os = require('node:os'), path = require('node:path');
const {spawn} = require('node:child_process');
const root = path.resolve(__dirname, '..');
const [dir, ...only] = process.argv.slice(2);
if (!dir) throw Error('Pass the resources folder.');

function toml(text, key) {
  const m = text.match(new RegExp('^' + key + '\\s*=\\s*(\\[[\\s\\S]*?\\]|"[^"]*")', 'm'));
  if (!m) return null;
  const v = m[1].replace(/#[^\n]*/g, '');
  return v.startsWith('[') ? [...v.matchAll(/"([^"]*)"/g)].map((x) => x[1]) : v.slice(1, -1);
}
const pages = [];
for (const name of fs.readdirSync(dir).sort()) {
  if (only.length && !only.includes(name)) continue;
  const file = path.join(dir, name, 'resource.toml');
  if (!fs.existsSync(file)) continue;
  const text = fs.readFileSync(file, 'utf8');
  const entry = toml(text, 'ui_page');
  if (!entry) continue;
  const scripts = new Set([...(toml(text, 'client_scripts') || []), ...(toml(text, 'scripts') || [])]);
  const files = {};
  for (const f of toml(text, 'files') || []) {
    if (!scripts.has(f) && !/\.luau?$/.test(f)) files[f] = path.join(dir, name, f);
  }
  files[entry] = path.join(dir, name, entry);
  pages.push({name, entry, files});
}
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'sixm-live-pages-'));
const manifest = path.join(tmp, 'pages.json'), go = path.join(tmp, 'go');
fs.writeFileSync(manifest, JSON.stringify(pages));

async function run(shared) {
  const port = 9400 + Math.floor(Math.random() * 400);
  const env = {...process.env, SIXM_LIVE_MANIFEST: manifest, SIXM_GO_FILE: go, SIXM_HOLD_SECS: '6',
    WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: '--remote-debugging-port=' + port};
  if (!shared) env.SIXM_NO_STAGE = '1';
  fs.rmSync(go, {force: true});
  const child = spawn('cargo', ['test', '--release', '--offline', '-p', 'sixm-nui-host', '--test', 'stage_harness',
    'live_pages', '--', '--ignored', '--nocapture'], {cwd: root, env, windowsHide: true});
  let out = '';
  child.stderr.on('data', (d) => { out += d; });
  child.stdout.on('data', (d) => { out += d; });
  const done = new Promise((r) => child.on('exit', r));
  // Attach before the pages load: every frame waits for us when it starts.
  let version;
  for (let i = 0; i < 600 && !version; i++) {
    if (!out.includes('WAITING')) { await new Promise((r) => setTimeout(r, 200)); continue; }
    try { version = await (await fetch(`http://127.0.0.1:${port}/json/version`)).json(); } catch { await new Promise((r) => setTimeout(r, 200)); }
  }
  if (!version) { child.kill(); throw Error('no browser to watch:\n' + out.slice(-3000)); }
  const ws = new WebSocket(version.webSocketDebuggerUrl);
  await new Promise((r) => ws.onopen = r);
  let id = 0;
  const sessions = new Map(), targets = new Map(), problems = [];
  const send = (method, params = {}, sessionId) => ws.send(JSON.stringify({id: ++id, method, params, sessionId}));
  const watch = (sessionId) => {
    send('Runtime.enable', {}, sessionId);
    send('Log.enable', {}, sessionId);
    send('Target.setAutoAttach', {autoAttach: true, waitForDebuggerOnStart: true, flatten: true}, sessionId);
    send('Runtime.runIfWaitingForDebugger', {}, sessionId);
  };
  ws.onmessage = ({data}) => {
    const m = JSON.parse(data);
    if (m.method === 'Target.attachedToTarget') {
      sessions.set(m.params.sessionId, m.params.targetInfo.targetId);
      targets.set(m.params.targetInfo.targetId, m.params.targetInfo.url);
      watch(m.params.sessionId);
    } else if (m.method === 'Target.targetInfoChanged' && m.params.targetInfo.url) {
      targets.set(m.params.targetInfo.targetId, m.params.targetInfo.url);
    } else if (m.method === 'Runtime.exceptionThrown') {
      const d = m.params.exceptionDetails;
      problems.push([m.sessionId, 'exception: ' + (d.exception?.description || d.text).split('\n')[0]]);
    } else if (m.method === 'Log.entryAdded' && m.params.entry.level === 'error') {
      problems.push([m.sessionId, m.params.entry.source + ': ' + m.params.entry.text.split('\n')[0]]);
    } else if (m.method === 'Runtime.consoleAPICalled' && m.params.type === 'error') {
      problems.push([m.sessionId, 'console.error: ' + m.params.args.map((a) => a.value ?? a.description).join(' ').slice(0, 200)]);
    }
  };
  send('Target.setDiscoverTargets', {discover: true});
  send('Target.setAutoAttach', {autoAttach: true, waitForDebuggerOnStart: true, flatten: true});
  await new Promise((r) => setTimeout(r, 500));
  fs.writeFileSync(go, '');
  const code = await done;
  ws.close();
  const names = new Map();
  const urls = new Map([...sessions].map(([s, t]) => [s, targets.get(t) || '']));
  for (const [s, u] of urls) {
    const owner = (u.match(/sixmnui\.r\d+-(\d+)\.localhost/) || [])[1];
    names.set(s, owner ? pages[Number(owner) - 1]?.name ?? u : u);
  }
  // Mount order gives the epochs: the stage document is not counted.
  const found = new Map();
  for (const [s, text] of problems) {
    const who = names.get(s) || '?';
    const key = who + ' | ' + text.replace(/sixmnui\.r\d+-\d+\.localhost/g, 'PAGE').replace(/top\d+-\d+/g, 'TOP');
    found.set(key, (found.get(key) || 0) + 1);
  }
  const watched = [...names.values()].filter((n) => pages.some((p) => p.name === n)).length;
  return {code, out, found, watched};
}

(async () => {
  try {
    const shared = await run(true);
    if (shared.code !== 0) throw Error('shared view run failed:\n' + shared.out.slice(-4000));
    const alone = await run(false);
    if (alone.code !== 0) throw Error('view-per-page run failed:\n' + alone.out.slice(-4000));
    const state = (shared.out.match(/STATE (.*)/) || [])[1];
    console.log(`${pages.length} pages: ${pages.map((p) => p.name).join(', ')}`);
    console.log('stage: ' + (shared.out.match(/STAGE (.*)/) || [])[1]);
    console.log('frames: ' + state);
    console.log(`watched: ${shared.watched} pages in the shared view, ${alone.watched} in views of their own`);
    if (shared.watched !== pages.length) throw Error('not every page in the shared view was watched');
    const only = (a, b) => [...a.found.keys()].filter((k) => !b.found.has(k));
    for (const k of shared.found.keys()) console.log('  shared view: ' + k);
    for (const k of alone.found.keys()) console.log('  view each:   ' + k);
    const extra = only(shared, alone);
    if (extra.length) throw Error('only in the shared view:\n  ' + extra.join('\n  '));
    console.log('live pages: passed (no problem the pages do not also have in a view of their own)');
  } finally {
    fs.rmSync(tmp, {recursive: true, force: true});
  }
})().catch((e) => { console.error(e.message); process.exit(1); });
