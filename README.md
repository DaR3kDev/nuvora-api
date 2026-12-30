# nuvora-api

El servidor de [Nuvora](https://github.com/DaR3kDev/nuvora) en Rust, para Cloudflare Workers y Turso.
Está en construcción: por ahora tiene los usuarios (registro, inicio de sesión, perfil,
recuperación y dispositivos), las cuentas, las categorías, los movimientos, las transferencias, las
cajitas, las deudas y los movimientos que se repiten. Usa las mismas tablas, contraseñas y sesiones
que el servidor de la versión 2, así que los dos pueden trabajar a la vez.

- `src/router.rs`: las rutas.
- `src/auth`: usuarios, sesiones, dispositivos y límites de intentos.
- `src/records`: lo que cada persona registra.
- `src/caller.rs`: quién pregunta. Cada consulta solo ve los datos de su dueño.
- `src/rules`: reglas del dinero y las fechas, iguales a las de `rust/rules` en la app.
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

No pongas ahí las claves de la base de datos real: lo que pruebes se guardaría en ella, y borrar una
cuenta de prueba borraría una de verdad.

```bash
sqlite3 prueba.sqlite < tests/schema.sql
cargo run --example local_db -- prueba.sqlite 8126
npx wrangler dev
```
