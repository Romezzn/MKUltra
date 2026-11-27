<div align="center">

# MK//ULTRA

**Control nativo para ratones y teclados Logitech HID++ en Windows, sin G HUB.**
Rust puro · interfaz futurista · servicio que aplica tu configuración antes de iniciar sesión.

![MK//ULTRA — vista del G502 LIGHTSPEED](docs/screenshots/01-raton.png)

</div>

---

## ¿Qué es?

MK//ULTRA habla directamente el protocolo **HID++ 2.0** de Logitech para configurar
el ratón y el teclado sin instalar G HUB ni ningún driver. Consta de tres piezas:

| Pieza | Ejecutable | Para qué sirve |
|---|---|---|
| **App** | `mkultra.exe` | Interfaz con vista previa en vivo, editor RGB por tecla, perfiles internos y macros |
| **Servicio** | `mkultra-service.exe` | Servicio de Windows (LocalSystem, inicio automático): aplica tu configuración **desde el arranque, antes de iniciar sesión**, y de nuevo al reconectar o despertar un dispositivo |
| **Agente** | `mkultra.exe --agent` | Corre en tu sesión: ejecuta las **macros** de las teclas G, los bancos M1–M3 y la grabación con MR |

**Detección automática**: al enchufar un dispositivo o encender uno inalámbrico,
MK//ULTRA lo detecta al momento (avisos de conexión de Windows y del receptor
LIGHTSPEED). Si es un **ratón o un teclado** aparece en la app con la etiqueta
*NUEVO* y el servicio le aplica su configuración guardada; cualquier otro
dispositivo se ignora.

Dispositivos probados en hardware real: **G502 LIGHTSPEED** (receptor `046d:c539`) y
**G815** (`046d:c33f`). Cualquier dispositivo Logitech que exponga las mismas
*features* HID++ debería funcionar; el panel de diagnóstico muestra cuáles tiene el tuyo.

## Capturas

| | |
|---|---|
| ![Memoria interna del ratón](docs/screenshots/02-raton-memoria-interna.png) | ![Efectos del teclado](docs/screenshots/03-teclado-efectos.png) |
| **Memoria interna del G502**: niveles de DPI, botones, capa G-Shift y luces de cada perfil | **Efectos del G815**: onda con 6 direcciones, respiración y ciclo de color |
| ![RGB por tecla](docs/screenshots/04-teclado-rgb-por-tecla.png) | ![Macros](docs/screenshots/06-macros.png) |
| **RGB por tecla**: pincel, gotero y presets (distribución ISO española) | **Macros de las teclas G** con el agente de sesión |

![Teclas G y perfiles M](docs/screenshots/05-teclado-teclas-g.png)
*Teclas G1–G5 y M1–M3 grabadas en la memoria interna del teclado.*

## Funciones

### Ratón
- DPI con la lista real que anuncia el sensor (100–25 600 en el G502 HERO), presets rápidos.
- Tasa de sondeo, rueda de alta resolución e inversión.
- LEDs por zona: fijo, respiración, ciclo de color.
- Modo **memoria interna** o **control por software**.
- **Perfiles internos** (feature 0x8100): hasta 5 niveles de DPI con nivel por defecto y *sniper*, sondeo, corrección de ángulo, nombre, luces y los 11 botones (clic, tecla con modificadores, multimedia, funciones de DPI/perfil o desactivado), en capa normal y G-Shift.

### Teclado
- **RGB por tecla** (0x8081) con editor visual, pincel, gotero y presets (Neón, Synthwave, WASD, Apagado).
- **Efectos** por zona (0x8071): fijo, respiración, ciclo de color y **onda con dirección** (izquierda↔derecha, arriba↕abajo, centro↔bordes). Velocidad de 2,0 s a 1,0 s en pasos de 0,1 s.
- Brillo y tasa de sondeo.
- **Teclas desactivadas** (0x4522): Win, Menú, Bloq Mayús…
- **Teclas G1–G5 y M1–M3 en memoria interna**: funcionan sin MKUltra, antes de iniciar sesión y en otro PC.
- **Macros** por banco M1–M3: pulsar/mantener/soltar teclas, escribir texto Unicode, esperas, multimedia y abrir programas o URLs. Grabación desde el teclado: **MR → tecla G → escribe → MR**.

### Seguridad de las escrituras en flash
- Copia de seguridad completa en `C:\ProgramData\MKUltra\backups\` antes de cada escritura.
- Solo se modifican los bytes de lo que cambias; un perfil sin editar se reescribe idéntico.
- Se relee y compara el sector; si no coincide, se restaura el original.
- Se rechaza escribir si el perfil del dispositivo cambió desde que se leyó o no pasa su CRC.

## Instalación

1. Descarga `mkultra.exe` y `mkultra-service.exe` de la [última release](../../releases/latest) y ponlos en la **misma carpeta**.
2. Abre `mkultra.exe`.
3. En el panel **Servicio de arranque** pulsa **INSTALAR** (pide permisos de administrador). El servicio se registra con inicio automático y se reinicia solo si falla.
4. Ajusta tus dispositivos y pulsa **GUARDAR Y FORZAR**.
5. Para macros: panel **08 // Macros** → **Iniciar agente** y, si quieres, **Iniciar el agente con Windows**.

> Cierra G HUB antes de usar MK//ULTRA. Si tienes activada la **Iluminación dinámica** de Windows, desactívala para tus dispositivos Logitech (Configuración → Personalización → Iluminación dinámica) o competirá por los colores.

Desde la línea de comandos (como administrador):

```powershell
mkultra-service install     # registra e inicia el servicio
mkultra-service uninstall   # lo detiene y lo elimina
mkultra-service run         # bucle en consola, para depurar
```

## Compilar

Requiere Rust estable con la toolchain MSVC.

```powershell
cargo build --release
cargo test -p mk-core -p mk-gui
```

Los ejecutables quedan en `target\release\`.

## Arquitectura

```
crates/
├─ mk-core      Transporte HID (hidapi), HID++ 2.0, perfiles internos, macros, configuración
├─ mk-service   Servicio de Windows que aplica la configuración
└─ mk-gui       Interfaz (egui) + agente de macros (--agent)
```

- La configuración vive en `C:\ProgramData\MKUltra\config.json`, compartida por la app, el servicio y el agente.
- Cada proceso usa su propio *software id* HID++, así que pueden hablar con el mismo dispositivo a la vez sin mezclar respuestas.
- Logs: `C:\ProgramData\MKUltra\service.log` (servicio) y `%LOCALAPPDATA%\MKUltra\agent.log` (agente).

### Herramientas de diagnóstico

```powershell
cargo run -p mk-core --example probe                    # lista dispositivos, features y estado (solo lectura)
cargo run -p mk-core --example onboard_dump             # decodifica la memoria interna y hace copia de seguridad
cargo run -p mk-core --example sector -- keyboard 1     # volcado hexadecimal de un sector
```

## Pendiente

- Macros guardadas **dentro** de la memoria interna (el formato aún no está verificado con una muestra real; de momento las macros las ejecuta el agente).

## Licencia y créditos

MK//ULTRA es software libre bajo la **[GNU AGPL v3.0 o posterior](LICENSE)**.

Gran parte del conocimiento de protocolo (formato de los perfiles internos, CRC,
registros de botones, disposición de las *features* de DPI, iluminación y
sondeo) está portado del **[OpenMouse Project](https://github.com/OpenMouse-Project)**
(AGPL-3.0-or-later). El detalle de qué se ha tomado y de dónde está en
**[NOTICE.md](NOTICE.md)**, junto con las demás referencias (documentación HID++
de Logitech, Solaar, libratbag y OpenRGB).

Logitech, G502, G815, LIGHTSPEED y G HUB son marcas de Logitech. Este proyecto no
está afiliado a Logitech ni al OpenMouse Project.
