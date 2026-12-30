# Los datos personales

Qué guarda Nuvora de cada persona y cómo se protege. Si algo de esto cambia, cambia también aquí.

## Qué se guarda

| Dato | Para qué | Cómo queda en la base |
|---|---|---|
| Nombre | Saludar a la persona | **Cifrado** |
| Con quién es una deuda, y su nota | Las deudas | **Cifrado** |
| Descripción de cada cajita, y las notas de lo que entra y sale de ella | Las cajitas | **Cifrado** |
| IP y dispositivo de cada sesión | «Dónde está abierta la sesión» | **Cifrado**, y se borra después de que la sesión termina |
| IP y usuario de cada intento de entrar | Los límites de intentos | Solo un código hecho con la clave: no se puede volver atrás |
| Contraseña | Entrar | Solo su hash (Argon2id, o scrypt si es de la versión 2) |
| Código de recuperación | Cambiar una contraseña olvidada | Solo su hash |
| Usuario | Entrar | Se puede leer: hay que buscarlo |
| Valores, fechas y saldos iniciales | Las cuentas | Se pueden leer: la base los suma |
| Notas de movimientos y transferencias | Recordar qué fue | Se pueden leer: la base busca en ellas |
| Nombres de cuentas, categorías, cajitas y partes del salario | Ordenar | Se pueden leer: la base los ordena o busca en ellos |

No se guarda el correo, el teléfono, el documento ni la ubicación.

## El cifrado

- Lo hace `infrastructure/security/cipher.rs` con XChaCha20-Poly1305, antes de mandar el dato a la base. Quien
  copie la base sin la clave no lo puede leer, y si alguien lo cambia, no abre.
- La clave es `DATA_KEY`. Está solo en Cloudflare, aparte de la base y de `AUTH_SECRET`.
- **Si `DATA_KEY` se pierde o se cambia, lo cifrado no se puede recuperar.** Guarda una copia en un administrador de
  contraseñas, nunca en el repositorio.
- Lo que ya estaba sin cifrar se cifra solo: el nombre cuando la persona abre la app, las deudas y las
  cajitas cuando las mira, y la IP y el dispositivo cuando la sesión se renueva.
  Lo de quien no ha vuelto sigue como estaba.
- Una copia vieja de la base sigue teniendo los datos sin cifrar.
- Quien tenga a la vez la base y `DATA_KEY` puede leerlo todo. No es cifrado de extremo a extremo.

## Cuánto dura

- Una sesión termina a los 7 días sin usarse. Su IP y su dispositivo se borran la próxima vez que alguien entra.
- Los intentos de entrar sirven una hora y se borran con el siguiente intento de cualquiera.
- Al borrar la cuenta se borra todo lo de la persona en la base. Las copias que guarde Turso duran lo que diga su plan.

## Quién los ve

- Cada persona, solo lo suyo. `tests/integration/isolation.rs` prueba cada ruta con los datos de otra.
- Turso guarda la base y Cloudflare corre el servidor. Los registros de Cloudflare no llevan contraseñas, valores,
  notas ni lo que alguien busca.

`tests/integration/personal_data.rs` lee la base completa, como quien se la roba, y falla si encuentra un dato que
debía estar cifrado.

## Antes de publicar un servidor que no tenía `DATA_KEY`

1. Crea la clave y guarda una copia. En PowerShell:

   ```powershell
   $b = [byte[]]::new(48); [Security.Cryptography.RandomNumberGenerator]::Create().GetBytes($b); [Convert]::ToBase64String($b)
   ```

   En Linux o Mac: `openssl rand -base64 48`.
2. Ponla en Cloudflare: `npx wrangler secret put DATA_KEY`. Sin ella, el servidor responde 500 a todo.
3. Corre `migrations/0003_less_personal_data.sql`.
4. Publica. Volver a una versión anterior mostraría los textos cifrados.

## En GitHub

El repositorio es público y lo que llega a `main` se publica solo. Conviene proteger `main` y `developer`, para que nada
entre sin un pull request revisado, y encender las alertas de Dependabot, que avisan si una librería tiene una falla.
