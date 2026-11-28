<div align="center">

# MK//ULTRA

**Control nativo para ratones y teclados en Windows, sin el software de cada marca.**
Rust puro · interfaz futurista · servicio que aplica tu configuración antes de iniciar sesión.

![MK//ULTRA — vista del G502 LIGHTSPEED](docs/screenshots/01-raton.png)

</div>

---

## ¿Qué es?

MK//ULTRA configura ratones y teclados sin instalar G HUB, Synapse ni ningún
driver de fabricante:

- **Cualquier marca**: lleva dentro los drivers del
  [OpenMouse Project](https://github.com/OpenMouse-Project) (55 marcas de ratón y
  12 de teclado: Razer, SteelSeries, Corsair, HyperX, Glorious, Pulsar, Lamzu,
  Endgame Gear, Keychron, Wooting, Redragon…), ejecutados en un motor JavaScript
  integrado. DPI, sondeo, LOD, corrección de ángulo, Motion Sync, antirrebote…
  según lo que soporte cada modelo.
- **Logitech HID++ 2.0**: implementación nativa en Rust, más completa
  (memoria interna, teclas G, macros, RGB por tecla).

Consta de tres piezas:

| Pieza | Ejecutable | Para qué sirve |
|---|---|---|
| **App** | `mkultra.exe` | Interfaz con vista previa en vivo, editor RGB por tecla, perfiles internos y macros |
| **Servicio** | `mkultra-service.exe` | Servicio de Windows (LocalSystem, inicio automático): aplica tu configuración **desde el arranque, antes de iniciar sesión**, y de nuevo al reconectar o despertar un dispositivo |
| **Agente** | `mkultra.exe --agent` | Corre en tu sesión: ejecuta las **macros** de las teclas G, los bancos M1–M3 y la grabación con MR |

**Detección automática**: al enchufar un dispositivo o encender uno inalámbrico,
MK//ULTRA lo detecta al momento. **Todo ratón o teclado** aparece en la app con
la etiqueta *NUEVO*, sea de la marca que sea; cualquier otro dispositivo se ignora.

- Si un driver de OpenMouse lo reconoce, se puede configurar y el servicio le
  aplica su configuración guardada.
- Si ninguno lo reconoce, aparece como **«Sin driver · solo detectado»**: cada
  marca usa su propio protocolo y OpenMouse solo cubre los modelos que alguien
  ha analizado. No existe un protocolo común para el DPI o las luces.

Probado en hardware real: **G502 LIGHTSPEED** (`046d:c539`) y **G815**
(`046d:c33f`), tanto por la vía nativa como por el driver Logitech de OpenMouse.
El resto de marcas usa los drivers de OpenMouse tal cual, sin haberse probado
en MK//ULTRA con esos dispositivos.

## Capturas

| | |
|---|---|
| ![Memoria interna del ratón](docs/screenshots/02-raton-memoria-interna.png) | ![Efectos del teclado](docs/screenshots/03-teclado-efectos.png) |
| **Memoria interna del G502**: niveles de DPI, botones, capa G-Shift y luces de cada perfil | **Efectos del G815**: onda con 6 direcciones, respiración y ciclo de color |
| ![RGB por tecla](docs/screenshots/04-teclado-rgb-por-tecla.png) | ![Macros](docs/screenshots/06-macros.png) |
| **RGB por tecla**: pincel, gotero y presets (distribución ISO española) | **Macros de las teclas G** con el agente de sesión |

![Teclas G y perfiles M](docs/screenshots/05-teclado-teclas-g.png)
*Teclas G1–G5 y M1–M3 grabadas en la memoria interna del teclado.*

![Ajustes de la aplicación](docs/screenshots/07-ajustes.png)
*Ajustes: inicio con Windows, comportamiento de ✕ y — (bandeja o barra de tareas) e instalación.*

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

### Ventana, bandeja e instalación
- Ventana sin marco de Windows, con barra de título propia integrada en el diseño (arrastrar, doble clic para maximizar, ajuste a los bordes, esquinas redondeadas de Windows 11).
- Icono en la **bandeja del sistema**: clic para abrir, clic derecho → *Salir*.
- **Ajustes** (⚙ en la barra de título):
  - **Iniciar con Windows**, opcionalmente oculta en la bandeja.
  - Botón **✕**: ocultar en la bandeja o cerrar de verdad.
  - Botón **—**: minimizar a la barra de tareas o a la bandeja.
- Una sola instancia: abrirla otra vez trae al frente la que ya está en marcha.
- Al abrir una copia portátil, **ofrece instalarse** en `C:\Program Files\MKUltra` (menú Inicio, entrada en *Aplicaciones instaladas* para desinstalar, servicio de arranque e inicio con Windows). Se puede desactivar con *No volver a preguntar*.

### Seguridad de las escrituras en flash
- Copia de seguridad completa en `C:\ProgramData\MKUltra\backups\` antes de cada escritura.
- Solo se modifican los bytes de lo que cambias; un perfil sin editar se reescribe idéntico.
- Se relee y compara el sector; si no coincide, se restaura el original.
- Se rechaza escribir si el perfil del dispositivo cambió desde que se leyó o no pasa su CRC.

## Instalación

1. Descarga `mkultra.exe` y `mkultra-service.exe` de la [última release](../../releases/latest) y ponlos en la **misma carpeta**.
2. Abre `mkultra.exe`. Te preguntará si quieres **instalarla**: pulsa **INSTALAR** y acepta el aviso de Windows. Se copia a `C:\Program Files\MKUltra`, registra el servicio de arranque (inicio automático, se reinicia solo si falla) y, si lo marcas, se inicia con Windows en la bandeja.
   *(También puedes usarla portátil: **AHORA NO**, y el servicio se instala desde el panel **Servicio de arranque**.)*
3. Ajusta tus dispositivos y pulsa **GUARDAR Y FORZAR**.
4. Para macros: panel **08 // Macros** → **Iniciar agente** y, si quieres, **Iniciar el agente con Windows**.

Para desinstalar: *Configuración → Aplicaciones → Aplicaciones instaladas → MK//ULTRA*, o ⚙ → **DESINSTALAR…**. Tu configuración y las copias de seguridad de `C:\ProgramData\MKUltra` se conservan.

> Cierra G HUB antes de usar MK//ULTRA. Si tienes activada la **Iluminación dinámica** de Windows, desactívala para tus dispositivos Logitech (Configuración → Personalización → Iluminación dinámica) o competirá por los colores.

Desde la línea de comandos (como administrador):

```powershell
mkultra-service install     # registra e inicia el servicio
mkultra-service uninstall   # lo detiene y lo elimina
mkultra-service run         # bucle en consola, para depurar
```

## Compilar

Requiere Rust estable con la toolchain MSVC. El bundle de drivers de OpenMouse
(`crates/mk-core/js/openmouse.bundle.js`) va incluido en el repositorio, así que
no hace falta Node para compilar.

Para regenerarlo con otra versión de OpenMouse (necesita Node):

```powershell
git clone https://github.com/OpenMouse-Project/mouse-protocol vendor/mouse-protocol
git clone https://github.com/OpenMouse-Project/keyboard-protocol vendor/keyboard-protocol
cd crates/mk-core/js
npm install
node build.mjs
```

```powershell
cargo build --release
cargo test -p mk-core -p mk-gui
```

Los ejecutables quedan en `target\release\`.

## Arquitectura

```
crates/
├─ mk-core      Transporte HID (hidapi), HID++ 2.0, perfiles internos, macros, configuración
│  └─ js/       Drivers de OpenMouse + puente WebHID para el motor QuickJS integrado
├─ mk-service   Servicio de Windows que aplica la configuración
└─ mk-gui       Interfaz (egui) + agente de macros (--agent)
```

- La configuración vive en `C:\ProgramData\MKUltra\config.json`, compartida por la app, el servicio y el agente.
- Cada proceso usa su propio *software id* HID++, así que pueden hablar con el mismo dispositivo a la vez sin mezclar respuestas.
- Logs: `C:\ProgramData\MKUltra\service.log` (servicio) y `%LOCALAPPDATA%\MKUltra\agent.log` (agente).

### Herramientas de diagnóstico

```powershell
cargo run -p mk-core --example universal                # ratones y teclados de cualquier marca y su driver (solo lectura)
cargo run -p mk-core --example om_probe                 # interfaces HID con sus informes, como las ve OpenMouse (solo lectura)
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

Los drivers de ratones y teclados de otras marcas **son los de OpenMouse**,
incluidos sin modificar (salvo un ajuste de rendimiento documentado en NOTICE.md).

Las marcas citadas pertenecen a sus propietarios. Este proyecto no está
afiliado a ningún fabricante ni al OpenMouse Project.
