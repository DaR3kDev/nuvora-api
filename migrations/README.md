# Migraciones

Se corren en orden. Las pruebas usan las mismas, y `local_db` le corre a su archivo las que le falten.

| Archivo | Qué hace |
|---|---|
| `0001_initial_schema.sql` | Crea todas las tablas. **No la ejecutes en la base real:** ya las tiene |
| `0002_without_email.sql` | Quita el correo de los usuarios |
| `0003_less_personal_data.sql` | Borra los códigos de la versión 2, que podían tener correos, y agrega un índice para olvidar las sesiones terminadas. **No se puede deshacer.** Va después de `0002` |

Un cambio en una tabla también se escribe en `src/infrastructure/database/entities/`.

## Antes de `0002` en una base que ya tiene personas

Esta API necesita `0002`: sin ella no se puede registrar nadie. Pero **la versión 2 deja de funcionar**
con ella, y los correos no se pueden recuperar. Por eso, en este orden:

1. Mira quién no tiene usuario. Solo puede entrar con su correo, y debe elegir uno en su perfil:
   `SELECT id, name FROM auth_users WHERE username IS NULL`
2. Haz una copia de la base.
3. Apaga la versión 2.
4. Corre `0002` y publica esta API.

Si alguien sigue sin usuario, `0002` falla y no debe cambiar nada.
