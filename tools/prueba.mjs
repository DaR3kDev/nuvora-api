// Tries the server in Cloudflare with a database without real people.
// node tools/prueba.mjs preparar | tablas | publicar | revisar <address>
import { spawn, spawnSync } from 'node:child_process';
import { randomBytes, randomUUID } from 'node:crypto';
import { existsSync, readFileSync, writeFileSync } from 'node:fs';

const ROOT = new URL('../', import.meta.url);
const KEYS = new URL('.dev.vars.prueba', ROOT);
/** The ones of the app, which has the real database. */
const REAL_KEYS = new URL('../nuvora/.env', ROOT);
const WRANGLER = 'npx --yes wrangler@4';

function stop(message) {
  console.error(message);
  process.exit(1);
}

function readKeys(file) {
  const lines = readFileSync(file, 'utf8').matchAll(/^\s*(\w+)\s*=\s*(["']?)(.*?)\2\s*$/gm);
  return Object.fromEntries([...lines].map(([, name, , value]) => [name, value]));
}

const host = (url) => url?.replace(/^\w+:\/\//, '').replace(/\/.*$/, '').toLowerCase();

/** The keys of the test, only if they are not the ones of the real database. */
function testKeys() {
  if (!existsSync(KEYS)) stop('Primero corre: node tools/prueba.mjs preparar');
  const keys = readKeys(KEYS);
  const local = /^http:\/\/(127\.0\.0\.1|localhost)[:/]/.test(keys.TURSO_DATABASE_URL);
  if (!keys.TURSO_DATABASE_URL || !keys.AUTH_SECRET || (!keys.TURSO_AUTH_TOKEN && !local)) {
    stop('Faltan claves en .dev.vars.prueba.');
  }
  if (!local && !host(keys.TURSO_DATABASE_URL).includes('prueba')) {
    stop('El nombre de la base debe decir "prueba", para no confundirla con la real.');
  }
  if (existsSync(REAL_KEYS)) {
    const real = readKeys(REAL_KEYS);
    if (host(real.TURSO_DATABASE_URL) === host(keys.TURSO_DATABASE_URL)) {
      stop('Esa es la base de datos de la aplicación. Crea otra en Turso, solo para la prueba.');
    }
  }
  return keys;
}

async function run(keys, statements) {
  const steps = statements.map((sql, place) => ({
    stmt: { sql, args: [], want_rows: true },
    ...(place && { condition: { type: 'ok', step: place - 1 } }),
  }));
  const response = await fetch(
    `${keys.TURSO_DATABASE_URL.replace(/^libsql:/, 'https:').replace(/\/$/, '')}/v2/pipeline`,
    {
      method: 'POST',
      headers: {
        'content-type': 'application/json',
        ...(keys.TURSO_AUTH_TOKEN && { authorization: `Bearer ${keys.TURSO_AUTH_TOKEN}` }),
      },
      body: JSON.stringify({
        baton: null,
        requests: [{ type: 'batch', batch: { steps } }, { type: 'close' }],
      }),
    },
  );
  if (!response.ok) stop(`Turso respondió ${response.status}. Revisa la dirección y el token.`);
  const [first] = (await response.json()).results;
  const result = first.response?.result;
  const error = first.error ?? result?.step_errors.find(Boolean);
  if (error) stop(`Turso no pudo: ${error.message}`);
  return result.step_results;
}

function prepare() {
  if (existsSync(KEYS)) stop('.dev.vars.prueba ya existe. No lo cambié.');
  writeFileSync(
    KEYS,
    `# Only the database of the test, never the real one.
TURSO_DATABASE_URL=""
TURSO_AUTH_TOKEN=""
AUTH_SECRET="${randomBytes(32).toString('base64url')}"
`,
  );
  console.log('Listo. Abre .dev.vars.prueba y pega la dirección y el token de la base de prueba.');
}

async function createTables() {
  const keys = testKeys();
  const [found] = await run(keys, [
    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'",
  ]);
  const tables = Number(found.rows[0][0].value);
  if (tables) stop(`Esa base ya tiene ${tables} tablas. No la toqué: usa una vacía.`);
  const schema = readFileSync(new URL('tests/schema.sql', ROOT), 'utf8')
    .split(/;\s*(?:\r?\n|$)/)
    .filter((statement) => statement.trim());
  await run(keys, ['BEGIN IMMEDIATE', ...schema, 'COMMIT']);
  console.log(`Listo: ${schema.length} tablas e índices en ${host(keys.TURSO_DATABASE_URL)}.`);
}

/** Without the keys of this terminal, which would win over the ones of the file. */
function cleanEnv() {
  const { TURSO_DATABASE_URL, TURSO_AUTH_TOKEN, AUTH_SECRET, ...env } = process.env;
  return { ...env, WRANGLER_SEND_METRICS: 'false' };
}

async function publish(extra) {
  const keys = testKeys();
  const [found] = await run(keys, [
    "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name = 'auth_users'",
  ]);
  if (found.rows[0][0].value === '0') stop('Primero corre: node tools/prueba.mjs tablas');
  const dry = extra.includes('--dry-run') ? ' --dry-run' : '';
  const { status } = spawnSync(
    `${WRANGLER} deploy --env prueba --secrets-file .dev.vars.prueba${dry}`,
    { cwd: ROOT, env: cleanEnv(), shell: true, stdio: 'inherit' },
  );
  process.exit(status ?? 1);
}

/** What Cloudflare says that each request cost. Some versions of wrangler may not tell it. */
async function watchCost() {
  const tail = spawn(`${WRANGLER} tail --env prueba --format json`, {
    cwd: ROOT,
    env: cleanEnv(),
    shell: true,
    stdio: ['ignore', 'pipe', 'ignore'],
  });
  let text = '';
  tail.stdout.on('data', (piece) => (text += piece));
  await new Promise((done) => setTimeout(done, 12_000));
  return async () => {
    await new Promise((done) => setTimeout(done, 5_000));
    if (process.platform === 'win32') spawnSync(`taskkill /PID ${tail.pid} /T /F`, { shell: true });
    else tail.kill();
    return text.split(/\r?\n(?=\{)/).flatMap((one) => {
      try {
        const { cpuTime, outcome, event } = JSON.parse(one);
        const { hostname, pathname } = new URL(event.request.url);
        // The slow part of the passwords runs apart, with this made-up address.
        return [{ cpuTime, outcome, path: hostname === 'passwords' ? 'passwords' : pathname }];
      } catch {
        return [];
      }
    });
  };
}

const middle = (list) => [...list].sort((a, b) => a - b)[Math.floor(list.length / 2)];

async function check(address) {
  if (!/^https?:\/\/[^/]+\/?$/.test(address ?? '')) {
    stop('Escribe la dirección: node tools/prueba.mjs revisar https://…workers.dev');
  }
  const base = address.replace(/\/$/, '');
  const { hostname } = new URL(base);
  const local = hostname === 'localhost' || hostname === '127.0.0.1';
  if (!local && !hostname.startsWith('nuvora-api-prueba.')) stop('Ese no es el servidor de prueba.');
  const finish = local ? async () => [] : await watchCost();

  const took = {};
  const wrong = [];
  let cookie = '';
  async function ask(group, method, path, body, expected = 200) {
    const start = performance.now();
    const response = await fetch(`${base}/api/${path}`, {
      method,
      headers: {
        cookie,
        'expo-origin': 'nuvora://',
        ...(body && { 'content-type': 'application/json' }),
      },
      body: body && JSON.stringify(body),
    });
    const text = await response.text();
    (took[group] ??= []).push(performance.now() - start);
    if (response.status !== expected) {
      wrong.push(`${method} ${path}: ${response.status} ${text.slice(0, 120)}`);
    }
    const session = response.headers.getSetCookie().find((one) => one.includes('session_token='));
    if (response.ok && session) cookie = session.split(';')[0];
    try {
      return JSON.parse(text);
    } catch {
      return null;
    }
  }

  await ask('Conexión', 'GET', 'auth/ok');
  await ask('Sin sesión', 'GET', 'accounts', undefined, 401);
  const username = `prueba${Date.now().toString(36)}`;
  const password = randomBytes(12).toString('base64url');
  const email = `${username}@nuvora.invalid`;
  await ask('Contraseña', 'POST', 'auth/sign-up/email', { name: 'Prueba', username, email, password });
  if (cookie) {
    try {
      // One after another, because Cloudflare forgives the ones that only happen now and then.
      for (let i = 0; i < 6; i++) {
        await ask('Contraseña', 'POST', 'auth/sign-in/username', { username, password });
      }
      const account = randomUUID();
      const date = new Date().toISOString().slice(0, 10);
      const bank = { id: account, name: 'Banco', type: 'bank', initialBalance: 1000 };
      await ask('Guardar', 'POST', 'accounts', bank);
      const categories = (await ask('Leer', 'GET', 'categories')) ?? [];
      const categoryId = categories.find((one) => one.type === 'expense')?.id;
      const count = 15;
      for (let i = 0; i < count; i++) {
        const movement = { type: 'expense', amount: 10, accountId: account, categoryId, date };
        await ask('Guardar', 'POST', 'transactions', { id: randomUUID(), ...movement, note: '' });
      }
      const month = date.slice(0, 7);
      const reads = ['accounts', 'debts', 'pockets', 'recurring', 'export', `streak?day=${date}`];
      const monthly = ['budgets', 'salary-plan', 'summary', 'history', 'transactions'];
      reads.push(...monthly.map((path) => `${path}?month=${month}`));
      for (const path of reads) await ask('Leer', 'GET', path);
      const summary = await ask('Leer', 'GET', `summary?month=${month}`);
      if (summary?.balance !== 1000 - count * 10) wrong.push(`El saldo dio ${summary?.balance}`);
    } finally {
      const deleted = await ask('Contraseña', 'POST', 'auth/delete-user', { password });
      if (!deleted?.success) wrong.push(`Quedó sin borrar el usuario de prueba ${username}`);
    }
  }

  for (const [group, times] of Object.entries(took)) {
    console.log(`${group}: ${times.length} veces, ${middle(times).toFixed(0)} ms cada una`);
  }
  const costs = await finish();
  const slow = /^\/api\/auth\/(sign-(up|in)|delete-user)/;
  const apart = costs.filter((one) => one.path === 'passwords');
  const direct = costs.filter((one) => one.path !== 'passwords');
  for (const [name, some] of [
    ['peticiones con contraseña', direct.filter((one) => slow.test(one.path))],
    ['cálculo de la contraseña, aparte', apart],
    ['las demás', direct.filter((one) => !slow.test(one.path))],
  ]) {
    const times = some.map((one) => one.cpuTime).filter(Number.isFinite);
    const over = some.filter((one) => one.outcome !== 'ok').length;
    if (some.length) console.log(`Procesador, ${name}: ${some.length} vistas, ${over} cortadas`);
    if (times.length) console.log(`  normal ${middle(times)} ms, máximo ${Math.max(...times)} ms`);
  }
  if (!local && !costs.some((one) => Number.isFinite(one.cpuTime))) {
    console.log('El tiempo de procesador se mira en Cloudflare: nuvora-api-prueba, Metrics.');
  }
  if (wrong.length) stop(`\nFalló:\n${wrong.join('\n')}`);
  console.log('Todo respondió bien. El usuario de prueba quedó borrado.');
}

const [command, ...rest] = process.argv.slice(2);
const commands = { preparar: prepare, tablas: createTables, publicar: () => publish(rest), revisar: () => check(rest[0]) };
if (!Object.hasOwn(commands, command ?? '')) stop('Usa: preparar, tablas, publicar o revisar <dirección>');
await commands[command]();
