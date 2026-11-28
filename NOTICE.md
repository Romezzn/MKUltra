# Atribuciones / Notice

MKUltra es software libre bajo la **GNU Affero General Public License v3.0 o posterior**
(ver [LICENSE](LICENSE)). Copyright (C) 2026 MKUltra contributors.

## OpenMouse Project

MKUltra usa el [OpenMouse Project](https://github.com/OpenMouse-Project),
distribuido bajo **AGPL-3.0-or-later**, de dos maneras.

### Drivers incluidos (soporte universal)

MKUltra **incluye los drivers de OpenMouse** para configurar ratones y teclados
de cualquier marca que cubran:

| Paquete | Versión incluida |
|---|---|
| [`mouse-protocol`](https://github.com/OpenMouse-Project/mouse-protocol) | commit `088b7dd` (26-11-2026) |
| [`keyboard-protocol`](https://github.com/OpenMouse-Project/keyboard-protocol) | commit `abe8bde` (26-11-2026) |

- Se empaquetan en `crates/mk-core/js/openmouse.bundle.js` con
  `crates/mk-core/js/build.mjs` (esbuild) junto al puente de MKUltra
  (`crates/mk-core/js/entry.js`), que implementa WebHID y las APIs de navegador
  que esperan los drivers sobre la API HID nativa de Windows.
- El bundle se ejecuta con el motor **QuickJS** (MIT) a través de **rquickjs** (MIT).
- Los drivers se incluyen **sin modificar**, con una excepción aplicada al
  empaquetar (ver `PATCHES` en `build.mjs`): en
  `mouse-protocol/src/drivers/utechsmart/hid.ts`, la tabla de nombres de
  botones se construye al primer uso en lugar de al cargar el módulo, porque en
  QuickJS esa inicialización tardaba 38 s. El comportamiento del driver no cambia.
- El código fuente completo de ambos paquetes está en sus repositorios
  públicos, en las versiones indicadas.

### Protocolo portado a Rust (Logitech nativo)

Para los dispositivos Logitech HID++, MKUltra usa su propia implementación en
Rust, que porta de OpenMouse lo siguiente:

| Archivo de MKUltra | Qué se ha portado o contrastado | Origen en OpenMouse |
|---|---|---|
| `crates/mk-core/src/onboard.rs` | Funciones de la feature 0x8100, formato del directorio, CRC-16/CCITT de los sectores, disposición del perfil v1 (DPI, sondeo, botones, capa G-Shift, nombre), registros de 4 bytes de acciones de botón, secuencia de lectura/escritura de memoria y verificación | [`mouse-protocol/src/drivers/logitech/onboard-profiles.ts`](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/src/drivers/logitech/onboard-profiles.ts), [`hidpp.ts`](https://github.com/OpenMouse-Project/mouse-protocol/blob/main/src/drivers/logitech/hidpp.ts) |
| `crates/mk-core/src/hidpp.rs` | Disposición de parámetros de 0x2201 (DPI y lista de DPI con rangos), 0x8060 (tasa de informe), 0x8070/0x8071 (zonas y efectos), 0x8081 (presencia de zonas, color por tecla y fin de frame), 0x8040 (brillo), 0x8100 (modo interno/host) | `mouse-protocol/src/drivers/logitech/hidpp.ts`, [`keyboard-protocol/src/drivers/logitech/hid.ts`](https://github.com/OpenMouse-Project/keyboard-protocol/blob/main/src/drivers/logitech/hid.ts), `keyboard-protocol/src/logitech/index.ts` |
| `crates/mk-core/src/lighting.rs` | Ids de efecto RGB y codificación de color/periodo/intensidad | `mouse-protocol/src/drivers/logitech/rgb-effects.ts` |
| `crates/mk-core/src/discovery.rs` | Lista de product ids de receptores Logitech | `keyboard-protocol/src/logitech/index.ts`, `mouse-protocol/src/logitech/index.ts` |

El modelo de adaptador HID (agrupar colecciones HID por interfaz) se inspiró en
[OpenMouse-Bridge](https://github.com/OpenMouse-Project/OpenMouse-Bridge) (MIT).

Gracias al equipo de OpenMouse por documentar y verificar en hardware estos formatos.

## Otras referencias de protocolo

- Documentación pública de **Logitech HID++ 2.0**.
- **Solaar** (GPL-2.0) y **libratbag** (MIT): curva de descarga de batería de 0x1001,
  modo de rueda 0x2121, estructura del perfil v1.
- **OpenRGB** (GPL-2.0): disposición de los parámetros del efecto onda en
  teclados G815/G915 (velocidad y dirección).

De estos proyectos solo se ha tomado información de protocolo (constantes y
disposición de bytes), no código.

Logitech, G502, G815, LIGHTSPEED y G HUB son marcas de Logitech. MKUltra no
está afiliado a Logitech ni al OpenMouse Project.
