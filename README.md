# nuvora-api

El servidor de [Nuvora](https://github.com/DaR3kDev/nuvora) en Rust, para Cloudflare Workers y Turso.
Tiene todas las rutas del servidor de la versión 2, pero todavía no está publicado. Usa las mismas
tablas, sin el correo. Al quitarlo, la versión 2 deja de funcionar: el orden para cambiarse está en
[migrations/README.md](migrations/README.md).

Está dividido por funcionalidad, y cada módulo tiene las mismas cuatro capas. Lo explica
[docs/architecture.md](docs/architecture.md).

## Documentación de la API

Está en `/api/docs`, con [Scalar](https://scalar.com), y se puede probar ahí mismo. La genera
[Utoipa](https://docs.rs/utoipa) desde el código: cada ruta tiene su `#[utoipa::path]` en el
`presentation.rs` de su módulo, y los datos que viajan están en su `schemas.rs`. Una ruta nueva también
va en la lista de `src/documentation/openapi.rs`. Si algo no coincide con lo que responde el servidor,
`cargo test` falla.

## La web

Un navegador solo deja escribir desde la misma dirección del servidor. Si la web queda en otra, va en
`WEB_ORIGINS`, en `wrangler.toml`. Las dos tienen que ser del mismo dominio, como `app.nuvora.co` y
`api.nuvora.co`: con dominios distintos el navegador no manda la sesión. La app no necesita nada.

## Probar

```bash
cargo test
```

Para usarlo en este computador hacen falta Node, `cargo install worker-build` y el soporte de
WebAssembly (`rustup target add wasm32-unknown-unknown`).

En una terminal, la base de datos. La primera vez crea `prueba.sqlite` con todas las tablas:

```bash
cargo run --example local_db -- prueba.sqlite 8126
```

Y en otra terminal, el servidor, que queda en `http://127.0.0.1:8787`:

```bash
npx wrangler dev --env-file .env.example
```

Sin `--env-file` usa las claves de `.dev.vars`, que no se sube a GitHub. No pongas ahí las de la base
de datos real: lo que pruebes se guardaría en ella, y borrar una cuenta de prueba borraría una de
verdad.

## Publicar

Cloudflare publica `nuvora-api` con cada cambio de `main`, si pasan las pruebas. Lo hace con
`bash tools/publicar.sh`. Mientras se prueba, las claves guardadas en Cloudflare son las de la base
de datos de prueba: al poner las de la real, cada cambio de `main` les llega a las personas.
