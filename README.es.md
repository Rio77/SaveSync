<p align="center">
  <img src="assets/steamdeck-sync-logo.png" width="220" alt="SaveSync icon" />
</p>

<p align="center">
  <a href="https://ko-fi.com/C0C81CJ3BJ">
    <img src="https://img.shields.io/badge/♥%20Ko--fi-Support%20project-5667f1?style=flat"
         alt="Support me on Ko-fi">
  </a>
</p>

# SaveSync

> 🌐 **[Read in English](README.md)**

Sincronizador multiplataforma bajo demanda de partidas guardadas escrito en Rust para **Steam Deck (plugin de Decky Loader)** y **Windows PC (`savesync.exe`)**, usando tu cuenta personal de **Microsoft OneDrive**.

Sin servidores intermedios ni recopilación de datos: tus partidas viajan directamente entre tus equipos y tu propio OneDrive.

En Decky, la cabecera y la fila del juego indican cuándo se prepara, sube, descarga o verifica una partida. En **Cuenta → Actividad reciente** podés consultar las últimas 100 operaciones locales en ambos dispositivos. Las comprobaciones sin cambios son silenciosas.

<p align="center">
  <a href="docs/screenshots/windows.png"><img src="docs/screenshots/windows.png" width="64%" alt="Biblioteca y estado de las partidas en Windows"></a>
  <a href="docs/screenshots/games.svg"><img src="docs/screenshots/games.svg" width="22%" alt="Juegos y subidas pendientes en Steam Deck"></a>
</p>

<details>
  <summary>Más en Steam Deck · Subidas, espacio en OneDrive y sincronización automática</summary>

<p align="center">
  <a href="docs/screenshots/upload.svg"><img src="docs/screenshots/upload.svg" width="27%" alt="Subida de una partida en curso"></a>
  <a href="docs/screenshots/cloud.svg"><img src="docs/screenshots/cloud.svg" width="27%" alt="Espacio en OneDrive por juego"></a>
  <a href="docs/screenshots/account.svg"><img src="docs/screenshots/account.svg" width="27%" alt="Sincronización automática y carpetas de juegos"></a>
</p>
</details>

## Sincronización automática opcional

En **Cuenta** activá la sincronización automática para favoritos o todos los juegos. Podés excluir títulos desde **···** sin perder la sincronización manual. Elegí si querés comparar al iniciar, al pulsar Actualizar o subir al cerrar un juego reconocido. Los cambios en ambos equipos y las copias distintas sin historial requieren revisión manual.

En Windows podés iniciar con tu sesión, iniciar en la bandeja o minimizar al cerrar. Para detectar cierres dejá SaveSync abierto o en la bandeja. En Deck, la detección requiere que Steam informe del cierre del juego. Abrí SaveSync y comprobá el estado antes de jugar en otro dispositivo y antes de suspender. El inicio del juego no espera una descarga. Las opciones son locales y la automatización viene apagada.

## Funciones principales

- **Sincronización por contenido**. SaveSync compara los hashes SHA-256 de la copia local y la nube con la última sincronización en este equipo. La lista muestra el equipo de origen y cuánto tiempo pasó desde la subida.
- **Cola serial no bloqueante:** Permite encolar varios juegos o sincronizar favoritos (`Sync ★`) sin congelar la interfaz (favoritos, ocultar o renombrar siguen siendo instantáneos).
- **Backup atómico y restauración:** Antes de sobrescribir una partida local crea y verifica un respaldo completo (en carpeta personalizable en PC y Deck), manteniendo 1 respaldo por juego con **Restaurar backup** en 1 clic.
- **Detección automática (Steam y No-Steam):** Detecta juegos de Steam, prefijos Proton y carpetas de juegos externas mediante manifiesto de rutas y heurística, además de permitir elegir carpetas manualmente o añadir juegos propios.
- **Portadas y renombrado:** Carga carátulas locales de Steam y descarga portadas faltantes, con opción **Cambiar nombre** por juego.
- **Protección por juego abierto (Deck y Windows):** Detecta juegos actualmente en ejecución para evitar sobrescribir partidas mientras estás jugando.
- **Respaldo de configuración en OneDrive:** Los perfiles incluyen rutas como referencia. Solo se restauran favoritos, juegos ocultos y nombres personalizados. Las rutas y los juegos añadidos se conservan en este dispositivo.
- **Gestor de nube y Acceso Rápido:** Muestra la cuota de OneDrive frente al uso de SaveSync, permite borrar partidas de la nube y fijar el plugin directamente en el menú `···` de Steam Deck.

## Estado y selección de archivos

Si solo cambió una copia, SaveSync ofrece **Subir** o **Descargar**. Si ambas cambiaron, o son distintas y falta historial, la sincronización automática omite el juego. En el menú **···** podés forzar la dirección o restaurar el backup local. Si la nube no responde, aparece **Sin verificar**. Actualizá la lista antes de decidir.

Actualizá ambos equipos a 1.4.0 o posterior antes de usar la selección. Una versión anterior puede reemplazar la carpeta completa al descargar una copia parcial.

1. Asigná el mismo nivel de carpeta en ambos equipos. Las rutas absolutas pueden ser distintas.
2. En **··· → Archivos a sincronizar**, desactivá **Carpeta completa**, marcá los archivos y guardá. Si usás SaveGames, dos archivos de Book llegan como `Book/uno.sav` y `Book/dos.sav`. Si elegís Book en ambos equipos, llegan directamente ahí.
3. Subí desde el equipo con la partida que querés conservar. Si ya hay una copia diferente y falta historial, usá **Forzar subida**. La descarga conserva los archivos ajenos a la selección, incluidos los ajustes locales. El backup local sigue siendo completo.
4. La otra máquina adopta la selección al descargar si no tenía una lista propia. Si hay listas distintas se descargan solo los archivos en común. Mantené la misma lista en ambos lados y marcá las ranuras nuevas cuando aparezcan. Por defecto se sincroniza la carpeta completa.

## Cómo elegir la carpeta de partida

En Windows, SaveSync busca en Documentos y en las carpetas `Documentos/My Games` y `Documents/My Games` de OneDrive. Las rutas manuales tienen prioridad. Para Dragon Quest VII Reimagined elegí `release/Saved/SaveGames` para incluir también la subcarpeta `Book`.

En Steam Deck, si falta la ruta de partida, el selector se abre en `steamapps/compatdata/<id>/pfx` cuando encuentra el prefijo. Navegá hasta la carpeta de partidas antes de confirmar. Si el juego todavía no creó su prefijo, ejecutalo una vez y volvé a escanear.

## Instalación

### Steam Deck (Decky Loader)
1. Descarga `SaveSync-Decky-vX.Y.Z.zip` desde Releases.
2. Activa el **Modo Desarrollador** en Decky Loader e instala el plugin desde el archivo ZIP (o extrae `SaveSync/` dentro de `~/homebrew/plugins/`).
3. Entra en **Cuenta → Conectar Microsoft OneDrive** (se recomienda vincular la primera vez en Modo Escritorio).

### Windows x64
1. Descarga `SaveSync-Windows-x64-vX.Y.Z.zip` desde Releases.
2. Descomprime `SaveSync/` en cualquier carpeta (manteniendo juntos `savesync.exe`, `rclone.exe` y `data/`) y abre `savesync.exe`.
3. Inicia sesión una sola vez desde **Cuenta → Conectar Microsoft OneDrive**.

## Seguridad y privacidad

- Los tokens OAuth viven únicamente en almacenamiento local por dispositivo (`~/.config/SaveSync/rclone/` con permisos `0o700`/`0o600` en Linux, `%LOCALAPPDATA%\SaveSync\rclone\` en Windows) y jamás se suben en respaldos de configuración.
- Se rechazan symlinks, junction points y secuencias path traversal (`..`) al escanear y extraer archivos, usando staging temporal y reemplazo atómico.
- Todos los subprocesos (`rclone`, `savesync-core`) se ejecutan con listas explícitas de argumentos (`shell=False`).

## Eden en Windows y Steam Deck

1. Abrí el juego en Eden, guardá una vez y cerrá el emulador. En SaveSync pulsá **Actualizar** y elegí **Eden**.
2. Comprobá el título y su carpeta. Si hay varias cuentas, elegí la carpeta del juego en la cuenta correcta. La última parte de la ruta debe coincidir con los 16 caracteres del identificador del juego.
3. Subí la partida desde el equipo de origen. En el otro equipo, cerrá Eden y actualizá SaveSync antes de descargar. Cada equipo puede usar un perfil diferente.

SaveSync busca la NAND local y lee los identificadores de partidas y de la caché de Eden. Si no conoce el nombre, muestra el identificador. Podés cambiar el nombre sin perder la asociación. Se sincroniza la carpeta de ese título, salvo que selecciones archivos concretos. No incluye la configuración general, ROM, claves ni otras partidas.

Mientras Eden esté abierto se bloquean las transferencias de sus juegos. La sincronización al cerrar requiere que SaveSync detecte el proceso en Windows o que Steam notifique el cierre del acceso directo asociado en Deck. Si no ocurre, usá **Actualizar**. Las instalaciones portátiles fuera de las rutas estándar pueden requerir asignación manual.

Eden · [TitleDB](https://github.com/blawar/titledb) · US.en.json → data/eden-names.tsv.gz (ID + title).

## Pruebas de emuladores en 1.6.0

- La biblioteca muestra una plataforma por cada emulador con juegos visibles. Yuzu y Ryujinx consultan el catálogo local de Switch. En Ryujinx la detección se limita a partidas con ExtraData0 y datos en la carpeta 0. En PPSSPP, RPCS3 y Vita3K se intenta leer el título de PARAM.SFO. Cemu, Citra y Azahar usan el identificador de la carpeta.
- RetroArch, mGBA y melonDS buscan archivos de guardado en saves. PCSX2, DuckStation y Dolphin buscan tarjetas en memcards o GC. Dolphin admite también archivos GCI individuales. Se prueban ubicaciones convencionales de usuario y subcarpetas del emulador en las raíces configuradas. Las rutas personalizadas, enlaces y distribuciones portátiles pueden no detectarse.
- Creá la tarjeta en ambos equipos con el mismo nombre de archivo y el mismo formato. Cada tarjeta es una unidad de sincronización. Cargar una copia o recuperar su backup reemplaza **todas las partidas de esa tarjeta**. Los demás archivos de la carpeta quedan intactos. Revisá el nombre del archivo porque el número mostrado depende del orden local. La lista de contenido es orientativa y algunos títulos aparecen como códigos.
- Cerrá el emulador antes de transferir. Si hay varios perfiles, verificá la ruta de cada equipo. Para iniciar pruebas, usá copias y solo favoritos. El cierre automático en Deck depende de asociar el acceso directo con el emulador. Si el juego se lanzó por otro medio, usá Actualizar.

En Windows, el control de la barra inferior y el de Ajustes comparten la misma preferencia de sincronización automática. Mientras la biblioteca está abierta se comprueban las partidas cada minuto si está habilitada la comprobación periódica. Podés desactivarla en Ajustes. Se respetan la pausa, las exclusiones y el filtro de favoritos. Al cerrar la ventana se suspende la comprobación periódica y se conserva la detección opcional de cierre de juegos en la bandeja.

## SteamGridDB

En Cambiar portada, abrí SteamGridDB y guardá tu [clave personal](https://www.steamgriddb.com/profile/preferences/api) en cada equipo. Se almacena localmente en steamgriddb.key, en texto plano, fuera de las copias de configuración. Sin clave se siguen usando Steam y Lutris.
