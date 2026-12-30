# Arquitectura

Un solo servidor, dividido por funcionalidad. Cada módulo tiene las mismas cuatro capas.

```
src/
├── lib.rs             lo que se ve desde afuera
├── bootstrap/         arma el servidor
│   ├── worker.rs      por aquí entra Cloudflare: hace de main.rs
│   ├── app.rs         junta rutas y middleware
│   ├── routes.rs      todas las direcciones
│   ├── middleware.rs  límite por minuto, origen, CORS y cabeceras de seguridad
│   └── state.rs       lo que necesita cada petición
├── config/            configuración tipada: settings (qué) y environment (de dónde sale)
├── shared/            error, response, types y utils: no conoce ningún módulo
├── infrastructure/    base de datos, sesiones, contraseñas y cifrado, y registros
├── modules/           lo que hace Nuvora
└── documentation/     OpenAPI y la página de Scalar
migrations/            el esquema
tests/integration/     el servidor completo, con las tablas reales en memoria
examples/local_db.rs   una base en este computador que responde como Turso
tools/publicar.sh      lo que corre Cloudflare para publicar
.github/               lo que se revisa en cada pull request
```

## El camino de una petición

1. `worker.rs` lee la configuración y le pasa la petición a Axum.
2. `middleware.rs` cuenta las de cada sesión, o de cada dirección si no hay una, y rechaza las que
   escriben desde otra página. Todo eso antes de leer el cuerpo o preguntarle a la base.
3. `presentation` lee los datos y llama a `application`.
4. `application` junta las consultas de `infrastructure` y las manda con `Records`, que revisa la sesión
   en el mismo viaje.

## Las capas

| Archivo | Qué tiene | Qué no puede conocer |
|---|---|---|
| `domain` | Qué es y sus reglas, con errores tipados | La web, la base de datos |
| `application` | Lo que una persona puede hacer; decide qué va en cada transacción | La web, cómo se escribe una consulta |
| `infrastructure` | Las consultas, con SeaORM, y cómo se leen sus filas | La web |
| `presentation` | Lee la petición, escribe la respuesta y le pone estado a cada error | Cómo se escribe una consulta |

Una capa que crece se parte sin cambiar de reglas: `auth/domain/` y `users/domain/` son carpetas, y lo
que los aportes de las cajitas hacen solos está en `pockets/automatic/`. También hay archivos con un solo
tema, como `accounts/balances.rs`, `accounts/card.rs`, `salary_plan/month.rs` y `transactions/search.rs`.

Junto a ellas, `schemas.rs` describe el JSON de cada módulo para la documentación. No se ejecuta: la
leen Utoipa y `tests/integration/docs.rs`, que la compara con lo que el servidor responde de verdad.

`tests/integration/layers.rs` falla si una capa usa lo que no le toca, o si un archivo que no está en su
lista usa Cloudflare.

No hay interfaces para cada repositorio: solo existe una base de datos, y las pruebas usan la misma
con las tablas reales. Lo único que se cambia es `Database`, que es cómo se llega a ella.

## Los módulos

`auth` (sesiones, dispositivos, recuperación y límites de intentos), `users`, `accounts`,
`transactions` (con búsqueda e importación), `transfers`, `categories`, `budgets`, `pockets`,
`recurring_transactions`, `debts`, `salary_plan`, `streak` y `reports`.

Las metas de ahorro son parte de `pockets`. No hay notificaciones: la API nunca las ha tenido.

## El dinero

- Siempre en pesos enteros (`i64`). Los porcentajes se calculan en centésimas.
- Los saldos no se guardan: salen de los movimientos (`accounts/balances.rs`).
- Lo que tiene que mirar antes de escribir va en `Records::change`: nadie más escribe mientras tanto,
  y si algo falla no queda nada.
- El cliente elige el id de lo que crea. Mandar dos veces lo mismo lo guarda una vez, y con otros
  datos responde 409 (`is_repeated`).
- Toda consulta sobre datos de una persona lleva `owner(...)`, que sale de su sesión.
  `tests/integration/isolation.rs` intenta usar cada ruta con los datos de otra.
- `tests/integration/balances.rs` hace operaciones al azar y suma todo aparte después de cada una.
  `tests/integration/together.rs` hace muchas al mismo tiempo sobre una base en un archivo.

## Las contraseñas y las sesiones

- Las nuevas se guardan con Argon2id (46 MB, 2 pasadas). Calcularlo tarda más de lo que Cloudflare le da
  a una petición, así que lo hace un Durable Object aparte, que no guarda nada (`password_object.rs`).
- Los intentos se cuentan en la base, porque cada copia del servidor tiene su propia memoria
  (`auth/domain/attempts.rs`): 10 en 5 minutos por dirección, 20 en una hora por usuario y 10 registros
  en una hora por dirección.
- La sesión dura 7 días sin usarse. El código de recuperación sirve una vez, y solo se guarda su hash.
- Revisar una tarda a propósito, y mientras tanto el dueño pudo cambiarla. Por eso, al entrar, la
  sesión solo se guarda si la contraseña sigue siendo la misma (`insert_confirmed`). Lo que la pide
  otra vez, como cambiarla o borrar la cuenta, pasa por `confirm` y se escribe con `finish`.

## Los datos personales

El nombre de la persona, con quién es cada deuda y su nota, los textos de las cajitas, y la IP y el
dispositivo de cada sesión van cifrados. `infrastructure` los cifra al escribir la consulta, y se abren con
`Cipher` al leer la fila. Lo que solo hay que volver a encontrar, como la IP de un intento, pasa por
`Cipher::hide`. Qué más se guarda, por qué y cuánto dura está
en [datos-personales.md](datos-personales.md).

## Las consultas

- Las escribe SeaORM desde las tablas de `infrastructure/database/entities/`: si una columna no
  existe, no compila. Ninguna se escribe a mano, y `tests/integration/layers.rs` lo revisa.
- Las manda a Turso nuestro `Database`, no SeaORM: su conexión no funciona en Cloudflare Workers, y
  así varias consultas van en un solo viaje y en una sola transacción.
- `tests/integration/queries.rs` falla si alguna lee una tabla completa.

## Las validaciones

- **Validator** revisa los límites: valor más pequeño y más grande de los números, largo de los textos y
  tamaño de las listas (`shared/types/fields.rs`, `shared/utils/length.rs` y `users/domain`).
- El mensaje y cuál va primero los decide nuestro código. Validator entrega los errores sin un orden,
  así que con dos errores a la vez la persona vería uno u otro al azar.
- Los textos se cuentan como en la app, donde un emoji vale 2. Validator solo cuenta 1.
- No pasan por Validator: si falta un campo o es de otro tipo, las fechas, los identificadores y lo que
  depende de otro campo o de la base de datos. Ahí el mensaje dice algo que él no sabe.

## La configuración

La lee `config/settings.rs`. Si algo falta o está mal, el error dice cuál es, pero nunca su valor.

| Nombre | Qué es | Dónde va |
|---|---|---|
| `TURSO_DATABASE_URL` | La dirección de la base: `libsql://` o `https://` | Secreto en Cloudflare |
| `TURSO_AUTH_TOKEN` | La clave de la base. Solo puede faltar con una de este computador | Secreto en Cloudflare |
| `AUTH_SECRET` | Firma las sesiones. Al menos 32 caracteres; al cambiarlo, todos tienen que volver a entrar | Secreto en Cloudflare |
| `DATA_KEY` | Cifra los datos personales. Al menos 32 caracteres, distinta de `AUTH_SECRET`; **si se pierde o se cambia, esos datos se pierden** | Secreto en Cloudflare |
| `WEB_ORIGINS` | Las direcciones de la web, separadas por espacios. Puede quedar vacía | `wrangler.toml` |

En este computador salen de `.env.example`. `wrangler.toml` también tiene el límite de peticiones y el
Durable Object, y repite los dos en `env.prueba`: un cambio en uno va también en el otro.

## Lo que no se usa, y por qué

- **Tokio y `main.rs`**: Cloudflare Workers recibe cada petición y no deja abrir puertos.
- **El cliente `libsql`**: no se puede empaquetar junto a la versión de `worker` que usa la API. A
  Turso se le pregunta por HTTP, que es su forma oficial (`infrastructure/database/turso.rs`).
- **Argon2id para las contraseñas que ya existen**: las nuevas lo usan. Las de scrypt siguen sirviendo
  y no se convierten solas, porque la versión 2 no sabe leer Argon2id. Quien se registra o cambia su
  contraseña aquí ya no puede entrar por la versión 2.
- **El correo**: se entra con el usuario. `/api/auth/sign-up/email` conserva su nombre porque la app
  que ya tienen las personas la llama así, pero no guarda ninguno.
- **JWT**: las sesiones son las de la versión 2, en una cookie firmada. Así se pueden cerrar desde
  otro dispositivo, y nadie tiene que volver a entrar.
