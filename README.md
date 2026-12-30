<h1 align="center">
  <img src="https://raw.githubusercontent.com/DaR3kDev/nuvora/main/assets/images/icon.png" width="144" alt=""><br>
  Nuvora API
</h1>

<p align="center"><strong>El servidor de <a href="https://github.com/DaR3kDev/nuvora">Nuvora</a>: guarda las cuentas, los movimientos y los ahorros de cada persona.</strong></p>

<p align="center">
  <a href="#qué-hace">Qué hace</a> ·
  <a href="#seguridad">Seguridad</a> ·
  <a href="#usarla-en-tu-computador">Usarla en tu computador</a> ·
  <a href="#desarrollo">Desarrollo</a> ·
  <a href="#publicar">Publicar</a> ·
  <a href="docs/architecture.md">Arquitectura</a>
</p>

Es para la app de Android y la versión web, y por ahora está en pruebas. Está hecha en Rust con [Axum](https://docs.rs/axum), corre en
[Cloudflare Workers](https://workers.cloudflare.com) y guarda los datos en [Turso](https://turso.tech).

> [!WARNING]
> Usa las mismas tablas que la versión 2, pero sin el correo. Al quitarlo, la versión 2 deja de funcionar: sigue el
> orden de [migrations/README.md](migrations/README.md).

## Qué hace

| Parte                          | Qué guarda o calcula                                                             |
| ------------------------------ | -------------------------------------------------------------------------------- |
| **Usuarios**                   | Registro, sesiones, dispositivos y código para recuperar la cuenta. Sin correo.   |
| **Cuentas y tarjetas**         | El saldo de cada una y, en las tarjetas, cuánto pagar y cuándo.                   |
| **Movimientos**                | Ingresos, gastos y transferencias, con búsqueda e importación desde un archivo.   |
| **Movimientos que se repiten** | Al abrir la app, anota los que ya tenían fecha.                                  |
| **Cajitas**                    | Ahorros con meta, aporte de cada mes o un porcentaje de cada ingreso.             |
| **Deudas y préstamos**         | Lo que se debe y lo que deben, con cada abono.                                    |
| **Presupuestos y salario**     | El tope de cada categoría y el reparto del salario.                               |
| **Reportes**                   | Resumen del mes, comparación de meses, racha de días y descarga para Excel.       |

Todas las rutas están en `/api/docs`, con [Scalar](https://scalar.com), y se pueden probar ahí mismo.

## Seguridad

- Cada persona solo ve lo suyo. Lo de otra responde como si no existiera.
- Las contraseñas nuevas se guardan con Argon2id, y las más usadas, como `12345678`, no se aceptan.
- Hay un límite de intentos para adivinar una contraseña y otro de 300 peticiones por minuto.
- La sesión va en una cookie firmada que ninguna página puede leer, y se puede cerrar desde otro dispositivo.
- El nombre de la persona, con quién tiene deudas, lo que escribe en sus cajitas y desde dónde entra se guardan cifrados,
  con una clave que no está en la base. Lo demás que se guarda está en [Los datos personales](docs/datos-personales.md).
- Los registros no guardan contraseñas, direcciones completas ni lo que alguien busca.

## Usarla en tu computador

Necesitas [Rust](https://rustup.rs) y [Node.js](https://nodejs.org). La primera vez:

```sh
git clone https://github.com/DaR3kDev/nuvora-api.git
cd nuvora-api
rustup target add wasm32-unknown-unknown
cargo install worker-build
```

En una terminal, la base de datos. Crea `prueba.sqlite` con todas las tablas:

```sh
cargo run --example local_db -- prueba.sqlite 8126
```

En otra, el servidor:

```sh
npx wrangler dev --env-file .env.example
```

Queda en <http://127.0.0.1:8787/api/docs>.

> [!CAUTION]
> Sin `--env-file` usa las claves de `.dev.vars`, que no se sube a GitHub. No pongas ahí las de la base de datos real:
> lo que pruebes se guardaría en ella, y borrar una cuenta de prueba borraría una de verdad.

## Desarrollo

```sh
cargo test
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo clippy --target wasm32-unknown-unknown -- -D warnings
```

GitHub corre lo mismo en cada pull request, con [revisar.yml](.github/workflows/revisar.yml). Ábrelos hacia
`developer`: la revisión falla si otra rama va directo a `main`, salvo `hotfix/` y las de Dependabot.

Las pruebas usan el servidor completo con las tablas reales, sin internet. También suman el dinero aparte después de
operaciones al azar y hacen muchas peticiones al mismo tiempo.

- [Arquitectura](docs/architecture.md): los módulos, las capas, las reglas del dinero y la configuración.
- [Migraciones](migrations/README.md): cómo cambian las tablas.
- [Los datos personales](docs/datos-personales.md): qué se guarda, qué va cifrado y qué hacer antes de publicar.

**Una ruta nueva** lleva su `#[utoipa::path]` en el `presentation.rs` de su módulo y va en la lista de
`src/documentation/openapi.rs`. De ahí sale la documentación, y `cargo test` falla si no coincide con lo que responde
el servidor.

**La web en otra dirección** va en `WEB_ORIGINS`, en `wrangler.toml`. Las dos tienen que ser del mismo dominio, como
`app.nuvora.co` y `api.nuvora.co`: con dominios distintos, el navegador no manda la sesión. La app no necesita nada.

## Publicar

Cloudflare publica `nuvora-api` con cada cambio de `main`, si pasan las pruebas. Lo hace con
`bash tools/publicar.sh`. Mientras se prueba, las claves guardadas en Cloudflare son las de la base
de datos de prueba: al poner las de la real, cada cambio de `main` les llega a las personas.
