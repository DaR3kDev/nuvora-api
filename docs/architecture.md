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
├── infrastructure/    base de datos, sesiones y contraseñas, y registros
├── modules/           lo que hace Nuvora
└── documentation/     OpenAPI y la página de Scalar
migrations/            el esquema
tests/integration/     el servidor completo, con las tablas reales en memoria
```

## Las capas

| Archivo | Qué tiene | Qué no puede conocer |
|---|---|---|
| `domain` | Qué es y sus reglas, con errores tipados | La web, la base de datos |
| `application` | Lo que una persona puede hacer; decide qué va en cada transacción | La web, cómo se escribe una consulta |
| `infrastructure` | Las consultas, con SeaORM, y cómo se leen sus filas | La web |
| `presentation` | Lee la petición, escribe la respuesta y le pone estado a cada error | Cómo se escribe una consulta |

Junto a ellas, `schemas.rs` describe el JSON de cada módulo para la documentación. No se ejecuta: la
leen Utoipa y `tests/integration/docs.rs`, que la compara con lo que el servidor responde de verdad.

`tests/integration/layers.rs` falla si una capa usa lo que no le toca.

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

## Las contraseñas

- Revisar una tarda a propósito, y mientras tanto el dueño pudo cambiarla. Por eso, al entrar, la
  sesión solo se guarda si la contraseña sigue siendo la misma (`insert_confirmed`). Lo que la pide
  otra vez, como cambiarla o borrar la cuenta, pasa por `confirm` y se escribe con `finish`.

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
