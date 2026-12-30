# nuvora-api

El servidor de [Nuvora](https://github.com/DaR3kDev/nuvora) en Rust, para Cloudflare Workers y Turso.
Está en construcción: por ahora solo tiene el registro y el inicio de sesión. Usa las mismas tablas,
contraseñas y sesiones que el servidor de la versión 2, así que los dos pueden trabajar a la vez.

- `src/router.rs`: las rutas.
- `src/auth`: usuarios, sesiones y límites de intentos.
- `src/turso.rs`: cómo se le pregunta a la base de datos.
- `src/worker.rs`: lo único que sabe que corre en Cloudflare.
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

```bash
sqlite3 prueba.sqlite < tests/schema.sql
cargo run --example local_db -- prueba.sqlite 8126
npx wrangler dev
```
