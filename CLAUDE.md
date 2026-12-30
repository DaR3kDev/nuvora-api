# nuvora-api

API de finanzas personales para la app móvil y la web de Nuvora. Rust con Axum en Cloudflare Workers, y
Turso por HTTP. La arquitectura está en [docs/architecture.md](docs/architecture.md): léela antes de
agregar o mover algo.

## Comandos

```bash
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown -- -D warnings
```

Los cuatro tienen que pasar; GitHub corre los mismos en cada pull request. Para usarla en el computador,
mira «Usarla en tu computador» en el [README](README.md). En Windows, `cargo` no puede reemplazar `local_db.exe` mientras
está abierto: hay que cerrarlo o compilar con otro `CARGO_TARGET_DIR`.

## Reglas

- **Las reglas del dinero no cambian sin preguntar.** Si el código, las tablas y la documentación se
  contradicen, explica el problema y espera una decisión.
- El dinero va en pesos enteros (`i64`). Los saldos no se guardan: salen de los movimientos.
- Toda consulta sobre datos de una persona lleva `owner(...)` o `mine(...)`.
- Lo que mira antes de escribir va en `Records::change`. Lo demás, en `Records::run`.
- Lo que pide otra vez la contraseña pasa por `confirm` y se escribe con `finish`.
- Las consultas las escribe SeaORM. Ninguna se escribe a mano.
- Las reglas van en `domain` y `application`, nunca en `presentation`.
- Un cambio en una tabla es una migración nueva en `migrations/`, y también va en
  `src/infrastructure/database/entities/` y en las listas `MIGRATIONS` de `tests/common/mod.rs` y
  `examples/local_db.rs`. Las que ya existen no se editan.
- Una ruta nueva va en `src/bootstrap/routes.rs`, con su `#[utoipa::path]`, y en la lista de
  `src/documentation/openapi.rs`.
- Cada corrección lleva una prueba que falle sin ella.
- No agregues módulos ni dependencias que nadie pidió. Una librería nueva tiene que compilar para
  WebAssembly.

## Estilo

- Comentarios en inglés, cortos, que digan por qué. Los textos que ve la persona, en español.
- Los nombres de las pruebas dicen lo que se espera, como `money_is_not_used_twice`.
- Los commits, en español: `feat:`, `fix:`, `docs:`.

## Cuidado

- Cada cambio de `main` se publica solo, y ahí solo llega `developer`: los pull requests van a `developer`. No subas ni unas nada sin que te lo pidan.
- No leas ni muestres `.dev.vars*` ni `.env`, y no pongas ahí las claves de la base real.
- `0002_without_email.sql` borra los correos sin vuelta atrás: mira `migrations/README.md` antes.
- La app que ya está instalada depende de las rutas y de los mensajes de error. No los cambies de
  nombre.
