import { useEffect, useState } from "react";

export function isSpanishLocale(raw?: string | null): boolean {
  if (!raw || typeof raw !== "string") return false;
  const n = raw.trim().toLowerCase();
  return n === "spanish" || n === "latam" || n === "es" || n.startsWith("es-") || n.startsWith("es_");
}

function detectSpanishSync(): boolean {
  try {
    const win = window as unknown as { LocalizationManager?: { m_rgLocalesToUse?: string[] } };
    const loc = win?.LocalizationManager?.m_rgLocalesToUse?.[0];
    if (loc) return isSpanishLocale(loc);
  } catch {
    // ignore
  }
  try {
    if (document?.documentElement?.lang) return isSpanishLocale(document.documentElement.lang);
  } catch {
    // ignore
  }
  try {
    const nav = navigator.languages?.[0] || navigator.language;
    if (nav) return isSpanishLocale(nav);
  } catch {
    // ignore
  }
  return false;
}

let currentEs = detectSpanishSync();

function buildStrings(isEs: boolean) {
  return {
    title: "SaveSync",
    loading: isEs ? "Cargando SaveSync…" : "Loading SaveSync…",
    tabGames: isEs ? "Juegos" : "Games",
    tabCloud: isEs ? "Nube" : "Cloud",
    tabAccount: isEs ? "Cuenta" : "Account",
    connectedBadge: isEs ? "ONEDRIVE OK" : "ONEDRIVE OK",
    disconnectedBadge: isEs ? "SIN VINCULAR" : "NOT LINKED",
    syncAllBtn: isEs ? "Sincronizar todos" : "Sync All",
    syncAllBusy: isEs ? "Sincronizando…" : "Syncing…",
    syncOneBtn: "Sync",
    forceUploadBtn: isEs ? "Forzar subida ↑" : "Force Upload ↑",
    forceDownloadBtn: isEs ? "Forzar descarga ↓" : "Force Download ↓",
    restoreBackupBtn: isEs ? "Restaurar backup" : "Restore Backup",
    deleteBackupBtn: isEs ? "Eliminar backup local" : "Delete Local Backup",
    setManualPathBtn: isEs ? "Elegir carpeta manual…" : "Choose Folder Manually…",
    clearManualPathBtn: isEs ? "Usar ruta automática" : "Use Auto Path",
    removeCustomBtn: isEs ? "Quitar juego manual" : "Remove Custom Game",
    addCustomBtn: isEs ? "Añadir juego" : "Add Game",
    refreshBtn: isEs ? "Actualizar" : "Refresh",
    filterAll: isEs ? "Todos" : "All",
    filterPending: isEs ? "Pendientes" : "Pending",
    filterNoPath: isEs ? "Sin ruta" : "No folder",
    sortSmart: isEs ? "★ Auto" : "★ Smart",
    sortAZ: "A–Z",
    sortRecent: isEs ? "Recientes" : "Recent",
    statusUpToDate: isEs ? "Al día" : "Synced",
    statusUpload: isEs ? "Subir" : "Upload",
    statusDownload: isEs ? "Descargar" : "Download",
    statusNoSave: isEs ? "Sin partida" : "No save",
    chooseSaveSubfolder: isEs
      ? "Entrá en pfx y elegí la carpeta de partidas del juego."
      : "Open pfx and select the game's save folder inside it.",
    chooseFolderShort: isEs ? "Elegir ruta" : "Set folder",
    noGames: isEs
      ? "No se encontraron juegos todavía. Añade uno manualmente o vincula OneDrive."
      : "No games found yet. Add one manually or link OneDrive.",
    localLabel: "Deck",
    cloudLabel: isEs ? "Nube" : "Cloud",
    backupLabel: "Backup",
    noPathLabel: isEs ? "Carpeta no asignada" : "Folder not assigned",
    sourceAuto: isEs ? "Auto" : "Auto",
    sourceHeuristic: isEs ? "Detectado" : "Detected",
    sourceManual: isEs ? "Manual" : "Manual",
    sourceCustom: isEs ? "Personalizado" : "Custom",
    sourceCloudOnly: isEs ? "Solo nube" : "Cloud only",
    confirmRestoreTitle: isEs ? "¿Restaurar backup local?" : "Restore local backup?",
    confirmRestoreDesc: isEs
      ? "La partida actual se guardará como nuevo respaldo y se restaurará el backup guardado."
      : "Your current save will become the new backup and the stored backup will be restored.",
    confirmDeleteCloudTitle: isEs ? "¿Eliminar partida de OneDrive?" : "Delete save from OneDrive?",
    confirmDeleteCloudDesc: isEs
      ? "Solo se eliminará de la nube. Tu partida local y tu backup local no se tocarán."
      : "Only deleted from OneDrive. Your local save and local backup stay untouched.",
    cloudSectionTitle: isEs ? "Almacenamiento en OneDrive" : "OneDrive Storage",
    cloudConnectHint: isEs
      ? "Conecta tu cuenta de Microsoft OneDrive en la pestaña Cuenta."
      : "Connect your Microsoft OneDrive account in the Account tab.",
    cloudUsedLabel: isEs ? "Usado OneDrive" : "OneDrive Used",
    cloudFreeLabel: isEs ? "Disponible" : "Available",
    cloudTotalLabel: isEs ? "Total" : "Total",
    cloudSaveSyncUsed: isEs ? "Usado por SaveSync" : "Used by SaveSync",
    cloudGamesTitle: isEs ? "Partidas guardadas en la nube" : "Cloud Saved Games",
    cloudNoGames: isEs ? "No hay partidas guardadas en OneDrive todavía." : "No saves stored on OneDrive yet.",
    deleteCloudBtn: isEs ? "Eliminar de la nube" : "Delete from Cloud",
    accountTitle: isEs ? "Cuenta y Opciones" : "Account & Options",
    connectBtn: isEs ? "Conectar Microsoft OneDrive" : "Connect Microsoft OneDrive",
    disconnectBtn: isEs ? "Desconectar OneDrive" : "Disconnect OneDrive",
    openAuthBrowserBtn: isEs ? "Abrir inicio de sesión" : "Open Sign-in Page",
    cancelAuthBtn: isEs ? "Cancelar vinculación" : "Cancel Sign-in",
    authWaitingNote: isEs
      ? "Inicia sesión con tu cuenta personal de Microsoft. En Steam Deck conviene hacerlo la 1ª vez en Modo Escritorio si el navegador integrado bloquea el callback local."
      : "Sign in with your personal Microsoft account. On Steam Deck, Desktop Mode is recommended for the first sign-in if the built-in browser blocks localhost callbacks.",
    missingRcloneErr: isEs
      ? "Falta el binario rclone en el plugin (bin/rclone)."
      : "Missing rclone binary inside plugin (bin/rclone).",
    deviceNameLabel: isEs ? "Equipo" : "Device",
    backupsFolderLabel: isEs ? "Backups" : "Backups",
    quickAccessToggle: isEs ? "Acceso Rápido" : "Quick Access",
    quickAccessDesc: isEs
      ? "Fija SaveSync directamente en la barra ··· (sin entrar antes a Decky)"
      : "Pin SaveSync directly into Steam's ··· sidebar",
    toastQuickAccessOn: isEs ? "Acceso Rápido activado" : "Quick Access enabled",
    toastQuickAccessOff: isEs ? "Acceso Rápido desactivado" : "Quick Access disabled",
    addCustomTitle: isEs ? "Añadir juego" : "Add Game",
    addCustomDesc: isEs
      ? "Si un juego no aparece al escanear sus carpetas, añádelo aquí por nombre."
      : "If a game wasn't detected automatically, add it by name here.",
    customNameLabel: isEs ? "Nombre del juego" : "Game name",
    customIdLabel: isEs ? "ID compartido (opcional, mismo en PC y Deck)" : "Shared Cloud ID (optional, same on PC & Deck)",
    customFolderBtn: isEs ? "Elegir carpeta de partidas (opcional)" : "Pick Save Folder (optional)",
    customFolderOptionalHint: isEs
      ? "Si la dejas vacía intentaremos detectarla por nombre o podrás elegirla luego en Opciones."
      : "If left blank we'll try auto-detection by name or you can pick it later.",
    customSaveBtn: isEs ? "Guardar juego" : "Save Game",
    cancelBtn: isEs ? "Cancelar" : "Cancel",
    toastPathUpdated: isEs ? "Ruta de guardado guardada" : "Save folder updated",
    toastBackupDeleted: isEs ? "Backup local eliminado" : "Local backup deleted",
    toastCloudDeleted: isEs ? "Partida eliminada de OneDrive" : "Cloud save deleted",
    toastSyncDone: isEs ? "Sincronización completada" : "Sync completed",
    optionsHint: isEs ? "Opciones" : "Options",
    gameFoldersBtn: isEs ? "Carpetas" : "Folders",
    gameFoldersTitle: isEs ? "Carpetas de juegos (no Steam)" : "Game Folders (non-Steam)",
    gameFoldersHint: isEs
      ? "Añade carpetas donde instalas juegos (ej. /home/deck/Games) para detectar automáticamente sus partidas."
      : "Add folders where you install non-Steam games (e.g. /home/deck/Games) to auto-detect their saves.",
    addGameFolderBtn: isEs ? "+ Añadir carpeta" : "+ Add Folder",
    noGameFolders: isEs ? "No hay carpetas añadidas." : "No game folders added yet.",
    removeFolderBtn: isEs ? "Quitar carpeta" : "Remove folder",
    toastFolderAdded: isEs ? "Carpeta de juegos añadida" : "Game folder added",
    toastFolderRemoved: isEs ? "Carpeta de juegos quitada" : "Game folder removed",
    sourceFolder: isEs ? "Carpeta" : "Folder",
    refreshCoversBtn: isEs ? "Buscar portadas" : "Fetch Covers",
    onboardingTitle: isEs ? "Primeros pasos" : "Quick Setup",
    onboardingStep1: isEs ? "1. Conectar OneDrive" : "1. Connect OneDrive",
    onboardingStep2: isEs ? "2. Carpetas no Steam" : "2. Game Folders",
    runningNowBadge: isEs ? "En ejecución" : "Running now",
    runningWarnTitle: isEs ? "Juego en ejecución" : "Game currently running",
    runningWarnDesc: isEs
      ? "Este juego está abierto ahora. Sobrescribir su partida local puede hacer que la pierda al cerrar el juego. ¿Continuar?"
      : "This game is currently running. Overwriting its local save may lose changes when you exit. Continue?",
    confirmSyncAllTitle: isEs ? "Confirmar sincronización" : "Confirm Sync All",
    confirmSyncAllEmpty: isEs ? "Todas las partidas ya están al día." : "All saves are already up to date.",
    pinFavoriteBtn: isEs ? "Fijar en favoritos ★" : "Pin to Favorites ★",
    unpinFavoriteBtn: isEs ? "Quitar de favoritos ☆" : "Unpin Favorite ☆",
    hideGameBtn: isEs ? "Ocultar de la lista" : "Hide from list",
    hiddenGamesTitle: isEs ? "Juegos ocultos" : "Hidden Games",
    unhideGameBtn: isEs ? "Mostrar" : "Unhide",
    noHiddenGames: isEs ? "No hay juegos ocultos." : "No hidden games.",
    refreshCoverBtn: isEs ? "Actualizar portada" : "Refresh Cover",
    toastCoverUpdated: isEs ? "Portada actualizada" : "Cover updated",
    toastCoverMissing: isEs ? "No se encontró portada" : "Cover not found",
    cloudOtherUsed: isEs ? "Otros archivos OneDrive" : "Other OneDrive files",
    syncFavsBtn: isEs ? "Sync ★" : "Sync ★",
    queuedBadge: isEs ? "En cola" : "Queued",
    renameGameBtn: isEs ? "Cambiar nombre…" : "Rename…",
    renameModalTitle: isEs ? "Cambiar nombre del juego" : "Rename Game",
    renameModalHint: isEs
      ? "Usa el título oficial (como en Steam/IGDB) para encontrar la portada correcta."
      : "Use the official title (as in Steam/IGDB) to find the right cover art.",
    renameSaveAndCoverBtn: isEs ? "Guardar y buscar portada" : "Save & Fetch Cover",
    renameSaveOnlyBtn: isEs ? "Guardar" : "Save",
    renameResetBtn: isEs ? "Original" : "Reset",
    changeBackupsDirBtn: isEs ? "Cambiar carpeta de backups…" : "Change Backups Folder…",
    resetBackupsDirBtn: isEs ? "Usar predeterminada" : "Use Default",
    toastQueued: isEs ? "Añadido a la cola de sincronización" : "Added to sync queue",
    toastBackupsDirUpdated: isEs ? "Carpeta de backups actualizada" : "Backups folder updated",
    noFavsHint: isEs ? "No tienes juegos marcados en favoritos ★" : "No favorite games pinned yet",
    cloudConfigTitle: isEs ? "Respaldo de configuración en OneDrive" : "OneDrive Config Backup",
    cloudConfigHint: isEs
      ? "Guarda rutas manuales, carpetas, favoritos, ocultos y nombres personalizados sin credenciales."
      : "Backs up manual paths, folders, favorites, hidden games and custom names without credentials.",
    cloudConfigBackupBtn: isEs ? "Guardar config" : "Save Config",
    cloudConfigRefreshBtn: isEs ? "Ver respaldos" : "Load Backups",
    cloudConfigRestoreSharedBtn: isEs ? "Restaurar favoritos, ocultos y nombres" : "Restore Favorites, Hidden & Names",
    cloudConfigRestoreBtn: isEs ? "Restaurar" : "Restore",
    cloudConfigNone: isEs ? "Sin respaldos guardados aún." : "No backups stored yet.",
    cloudConfigConfirmTitle: isEs ? "¿Restaurar configuración?" : "Restore configuration?",
    cloudConfigConfirmDesc: isEs
      ? "Solo se restauran favoritos, juegos ocultos y nombres personalizados. Las rutas y los juegos añadidos se conservan en este dispositivo."
      : "Only favorites, hidden games and custom names are restored. Paths and custom games stay local.",
    cloudConfigConfirmCrossOsDesc: isEs
      ? "Este respaldo es de Windows: por seguridad solo restaurará favoritos, juegos ocultos y nombres (sin tocar tus rutas de SteamOS)."
      : "This backup is from Windows: for safety only favorites, hidden games and custom names will be restored (keeping your SteamOS paths).",
    toastConfigBackedUp: isEs ? "Configuración respaldada en OneDrive" : "Configuration backed up to OneDrive",
    toastConfigRestored: isEs ? "Configuración restaurada" : "Configuration restored",
  };
}

export type Strings = ReturnType<typeof buildStrings>;
let currentStrings: Strings = buildStrings(currentEs);
const listeners = new Set<() => void>();

export function useI18n(): { isEs: boolean; T: Strings } {
  const [, setTick] = useState(0);
  useEffect(() => {
    const cb = () => setTick((n) => n + 1);
    listeners.add(cb);
    return () => {
      listeners.delete(cb);
    };
  }, []);
  return { isEs: currentEs, T: currentStrings };
}

export const T: Strings = new Proxy({} as Strings, {
  get(_t, p) {
    return currentStrings[p as keyof Strings];
  },
});

export async function syncSteamLanguage(): Promise<void> {
  let detected = detectSpanishSync();
  try {
    const win = window as unknown as {
      SteamClient?: { Settings?: { GetCurrentLanguage?: () => Promise<string> | string } };
    };
    const getter = win?.SteamClient?.Settings?.GetCurrentLanguage;
    if (typeof getter === "function") {
      const lang = await Promise.resolve(getter());
      if (typeof lang === "string" && lang.trim()) {
        detected = isSpanishLocale(lang);
      }
    }
  } catch {
    // ignore
  }
  if (detected !== currentEs) {
    currentEs = detected;
    currentStrings = buildStrings(detected);
    listeners.forEach((cb) => cb());
  }
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "0 B";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let idx = 0;
  let val = bytes;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024;
    idx += 1;
  }
  return `${val >= 10 || idx === 0 ? val.toFixed(0) : val.toFixed(1)} ${units[idx]}`;
}

export function formatAge(ms: number, isEs: boolean): string {
  if (!ms) return "—";
  const diffSec = Math.max(0, Math.floor((Date.now() - ms) / 1000));
  if (diffSec < 60) return isEs ? "ahora" : "now";
  if (diffSec < 3600) return `${Math.floor(diffSec / 60)}m`;
  if (diffSec < 86400) return `${Math.floor(diffSec / 3600)}h`;
  return `${Math.floor(diffSec / 86400)}d`;
}

export const spanish = () => currentEs;
