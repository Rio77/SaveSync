<p align="center">
  <img src="assets/icon_256.png" width="96" alt="Icono de SaveSync" />
</p>

# SaveSync

> 🌐 **[Read in English](README.md)**

Sincronizador multiplataforma bajo demanda de partidas guardadas escrito en Rust para **Steam Deck (plugin de Decky Loader)** y **Windows PC (`savesync.exe`)**, usando tu cuenta personal de **Microsoft OneDrive**.

Sin servidores intermedios ni recopilación de datos: tus partidas viajan directamente entre tus equipos y tu propio OneDrive.

## Funciones principales

- **Sincronización inteligente (`Sync`, `Sincronizar todos`, `Sync ★`):** Calcula un hash SHA-256 determinista por carpeta de partidas. Si no hay cambios no transfiere nada; si difieren, elige automáticamente la versión más reciente (con opción de forzar subida o bajada).
- **Cola serial no bloqueante:** Permite encolar varios juegos o sincronizar favoritos (`Sync ★`) sin congelar la interfaz (favoritos, ocultar o renombrar siguen siendo instantáneos).
- **Backup atómico y restauración:** Antes de sobrescribir una partida local crea y verifica un respaldo completo (en carpeta personalizable en PC y Deck), manteniendo 1 respaldo por juego con **Restaurar backup** en 1 clic.
- **Detección automática (Steam y No-Steam):** Detecta juegos de Steam, prefijos Proton y carpetas de juegos externas mediante manifiesto de rutas y heurística, además de permitir elegir carpetas manualmente o añadir juegos propios.
- **Portadas y renombrado:** Carga carátulas locales de Steam y descarga portadas faltantes, con opción **Cambiar nombre** por juego.
- **Protección por juego abierto (Deck y Windows):** Detecta juegos actualmente en ejecución para evitar sobrescribir partidas mientras estás jugando.
- **Respaldo de configuración en OneDrive:** Los perfiles incluyen rutas como referencia. Solo se restauran favoritos, juegos ocultos y nombres personalizados. Las rutas y los juegos añadidos se conservan en este dispositivo.
- **Gestor de nube y Acceso Rápido:** Muestra la cuota de OneDrive frente al uso de SaveSync, permite borrar partidas de la nube y fijar el plugin directamente en el menú `···` de Steam Deck.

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

## Compilar desde el código fuente

- **Core + CLI de Steam Deck (`linux`):** `cargo build --locked --release -p savesync-deck-cli`
- **App de escritorio Windows (`x86_64`):** `cargo build --locked --release -p savesync-win` (o `scripts/build_windows.ps1`)
- **Frontend Decky:** `cd decky-plugin && npm ci --ignore-scripts && npm run build`
- **Paquetes completos:** `bash scripts/package_all.sh`

## Verificación de descargas

En cada cambio de main, GitHub Actions ejecuta las pruebas, audita dependencias y compila ambos ZIP. Descargá **SaveSync-verified** desde la ejecución oficial y extraé ese paquete externo. Antes de instalar, verificá los ZIP internos con GitHub CLI.

```powershell
gh attestation verify SaveSync-Decky-v1.3.3.zip --repo Rio77/SaveSync --signer-workflow Rio77/SaveSync/.github/workflows/verify.yml --source-ref refs/heads/main
gh attestation verify SaveSync-Windows-x64-v1.3.3.zip --repo Rio77/SaveSync --signer-workflow Rio77/SaveSync/.github/workflows/verify.yml --source-ref refs/heads/main
```

Ajustá el nombre a la versión descargada y comprobá el commit de origen. SHA256SUMS permite detectar descargas dañadas. Las compilaciones locales carecen de certificación de GitHub salvo que coincidan byte por byte con un paquete certificado. Este flujo no publica una Release.

Cada semana se ejecutan cargo-audit y npm audit y se compara la versión de rclone con la oficial. Revisá los avisos y las propuestas de Dependabot antes de integrarlas. Al cambiar rclone, actualizá ambos hashes oficiales en `scripts/package.py`.
