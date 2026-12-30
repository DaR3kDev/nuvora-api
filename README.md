# nuvora-api

El servidor de [Nuvora](https://github.com/DaR3kDev/nuvora) en Rust, para Cloudflare Workers y Turso.
Tiene todas las rutas del servidor de la versión 2, pero todavía no está publicado. Usa las mismas
tablas, contraseñas y sesiones, así que los dos pueden trabajar a la vez.

- `src/router.rs`: las rutas.
- `src/auth`: usuarios, sesiones, dispositivos y límites de intentos.
- `src/records`: lo que cada persona registra.
- `src/reports`: lo que se lee de todo eso: resumen, historial, plan de salario y exportación.
- `src/caller.rs`: quién pregunta. Cada consulta solo ve los datos de su dueño.
- `src/rules`: reglas del dinero y las fechas, iguales a las de `rust/rules` en la app.
- `src/turso.rs`: cómo se le pregunta a la base de datos.
- `src/worker.rs`: recibe las peticiones de Cloudflare.
- `src/passwords.rs`: calcula las contraseñas aparte, en un Durable Object, porque es lo más pesado.
- `tools/prueba.mjs`: publica el servidor de prueba y mide cómo responde.
- `examples/local_db.rs`: una base de datos de este computador que responde como Turso.

## Probar

```bash
cargo test
```

Para usarlo en este computador hacen falta Node, `cargo install worker-build` y el soporte de
WebAssembly (`rustup target add wasm32-unknown-unknown`). Crea `.dev.vars`, que no se sube a GitHub:

```ini
TURSO_DATABASE_URL="http://127.0.0.1:8126"
TURSO_AUTH_TOKEN=""
AUTH_SECRET="cualquier-texto-largo-solo-para-probar"
```

No pongas ahí las claves de la base de datos real: lo que pruebes se guardaría en ella, y borrar una
cuenta de prueba borraría una de verdad.

```bash
sqlite3 prueba.sqlite < tests/schema.sql
cargo run --example local_db -- prueba.sqlite 8126
npx wrangler dev
```

## Probar en Cloudflare

Hace falta una cuenta gratis de Cloudflare y otra base de datos en Turso, vacía y solo para esto.
Se publica como `nuvora-api-prueba`, con las claves de `.dev.vars.prueba`.

```bash
npx wrangler@4 login
node tools/prueba.mjs preparar   # crea .dev.vars.prueba: pega ahí la dirección y el token
node tools/prueba.mjs tablas     # crea las tablas, solo si la base está vacía
node tools/prueba.mjs publicar
node tools/prueba.mjs revisar https://nuvora-api-prueba.tu-nombre.workers.dev
```

`revisar` crea un usuario, lo usa, mide lo que tarda y lo borra.

Para que se publique sola con cada cambio de `main`, conecta el repositorio en Cloudflare desde
`nuvora-api-prueba`, en Settings, Builds. El comando para publicar es `bash tools/publicar.sh`.
