import React from "react";
import { FileSelectionType, openFilePicker } from "@decky/api";
import { ConfirmModal, Focusable, Navigation, PanelSection, PanelSectionRow, ToggleField, showModal } from "@decky/ui";
import { FaCloudDownloadAlt, FaCloudUploadAlt, FaExternalLinkAlt, FaEye, FaFolderOpen, FaSignInAlt, FaSignOutAlt, FaStar, FaSync, FaTimes, FaTrash, FaUndo } from "react-icons/fa";
import { AuthState, CloudConfigOverview, GameRecord, UiSettings } from "../api";
import { formatAge, useI18n } from "../i18n";

interface Props {
  auth: AuthState | null;
  gameRoots: string[];
  hiddenGames: GameRecord[];
  uiSettings: UiSettings;
  cloudConfigs: CloudConfigOverview | null;
  configBusy: boolean;
  busy: boolean;
  onStartAuth: () => void;
  onCancelAuth: () => void;
  onDisconnect: () => void;
  onToggleSidebar: (val: boolean) => void;
  onAddGameRoot: (folderPath: string) => Promise<void>;
  onRemoveGameRoot: (folderPath: string) => Promise<void>;
  onSetBackupsDir: (folderPath: string) => Promise<void>;
  onClearBackupsDir: () => Promise<void>;
  onUnhideGame: (gameId: string) => Promise<void>;
  onBackupConfig: () => Promise<void>;
  onListCloudConfigs: () => Promise<void>;
  onRestoreConfig: (profileId?: string, sharedOnly?: boolean) => Promise<void>;
}

export const AccountTab: React.FC<Props> = ({
  auth,
  gameRoots,
  hiddenGames,
  uiSettings,
  cloudConfigs,
  configBusy,
  busy,
  onStartAuth,
  onCancelAuth,
  onDisconnect,
  onToggleSidebar,
  onAddGameRoot,
  onRemoveGameRoot,
  onSetBackupsDir,
  onClearBackupsDir,
  onUnhideGame,
  onBackupConfig,
  onListCloudConfigs,
  onRestoreConfig,
}) => {
  const { isEs, T } = useI18n();

  const pickBackupsFolder = async () => {
    try {
      const res = await openFilePicker(
        FileSelectionType.FOLDER,
        auth?.backups_dir || "/home/deck",
        false,
        true
      );
      const chosen = res?.realpath || res?.path;
      if (chosen) {
        await onSetBackupsDir(chosen);
      }
    } catch {
      // cancelled
    }
  };

  const pickGameRoot = async () => {
    try {
      const res = await openFilePicker(
        FileSelectionType.FOLDER,
        gameRoots[0] || "/home/deck",
        false,
        true
      );
      const chosen = res?.realpath || res?.path;
      if (chosen) {
        await onAddGameRoot(chosen);
      }
    } catch {
      // cancelled
    }
  };

  const openAuthUrl = () => {
    if (!auth?.auth_url) return;
    try {
      Navigation.NavigateToExternalWeb(auth.auth_url);
    } catch {
      window.open(auth.auth_url, "_blank");
    }
  };

  return (
    <PanelSection title={T.accountTitle}>
      {auth && !auth.rclone_available && (
        <PanelSectionRow>
          <div className="ss-card" style={{ borderColor: "rgba(248,113,113,0.5)", color: "#fca5a5", fontSize: "11px" }}>
            {T.missingRcloneErr}
          </div>
        </PanelSectionRow>
      )}

      {auth?.auth_in_progress ? (
        <PanelSectionRow>
          <div className="ss-card">
            <div style={{ fontSize: "11px", color: "#cbd5e1", lineHeight: 1.4 }}>{T.authWaitingNote}</div>
            {auth.auth_url && (
              <>
                <Focusable
                  role="button"
                  tabIndex={0}
                  noFocusRing
                  className="ss-btn ss-btn-accent"
                  focusClassName="ss-focus"
                  onClick={openAuthUrl}
                  onOKButton={(e) => {
                    e.stopPropagation();
                    openAuthUrl();
                  }}
                >
                  <FaExternalLinkAlt size={10} />
                  <span>{T.openAuthBrowserBtn}</span>
                </Focusable>
                <div style={{ fontSize: "9.5px", color: "#7dd3fc", wordBreak: "break-all" }}>{auth.auth_url}</div>
              </>
            )}
            <Focusable
              role="button"
              tabIndex={0}
              noFocusRing
              className="ss-btn ss-btn-danger"
              focusClassName="ss-focus"
              onClick={onCancelAuth}
              onOKButton={(e) => {
                e.stopPropagation();
                onCancelAuth();
              }}
            >
              <FaTimes size={10} />
              <span>{T.cancelAuthBtn}</span>
            </Focusable>
          </div>
        </PanelSectionRow>
      ) : auth?.connected ? (
        <PanelSectionRow>
          <Focusable
            role="button"
            tabIndex={busy ? -1 : 0}
            noFocusRing
            className="ss-btn ss-btn-danger"
            focusClassName="ss-focus"
            aria-disabled={busy}
            onClick={() => {
              if (!busy) onDisconnect();
            }}
            onOKButton={(e) => {
              e.stopPropagation();
              if (!busy) onDisconnect();
            }}
          >
            <FaSignOutAlt size={11} />
            <span>{T.disconnectBtn}</span>
          </Focusable>
        </PanelSectionRow>
      ) : (
        <PanelSectionRow>
          <div className="ss-card">
            <div style={{ fontSize: "10.5px", color: "#94a3b8", lineHeight: 1.4 }}>{T.authWaitingNote}</div>
            <Focusable
              role="button"
              tabIndex={busy || !auth?.rclone_available ? -1 : 0}
              noFocusRing
              className="ss-btn ss-btn-accent"
              focusClassName="ss-focus"
              aria-disabled={busy || !auth?.rclone_available}
              onClick={() => {
                if (!busy && auth?.rclone_available) onStartAuth();
              }}
              onOKButton={(e) => {
                e.stopPropagation();
                if (!busy && auth?.rclone_available) onStartAuth();
              }}
            >
              <FaSignInAlt size={11} />
              <span>{T.connectBtn}</span>
            </Focusable>
            {auth?.auth_error ? (
              <div style={{ fontSize: "10.5px", color: "#fca5a5" }}>{auth.auth_error}</div>
            ) : null}
          </div>
        </PanelSectionRow>
      )}

      <PanelSectionRow>
        <div className="ss-card" style={{ gap: "6px" }}>
          <div style={{ fontSize: "11px", fontWeight: 700, color: "#e2e8f0" }}>{T.gameFoldersTitle}</div>
          <div style={{ fontSize: "10px", color: "#94a3b8", lineHeight: 1.35 }}>{T.gameFoldersHint}</div>
          {gameRoots.length === 0 ? (
            <div style={{ fontSize: "10.5px", color: "#94a3b8" }}>{T.noGameFolders}</div>
          ) : (
            gameRoots.map((dir) => (
              <Focusable
                key={dir}
                flow-children="row"
                style={{ display: "grid", gridTemplateColumns: "1fr 28px", gap: "5px", alignItems: "center" }}
              >
                <span style={{ fontSize: "10px", color: "#cbd5e1", wordBreak: "break-all" }}>{dir}</span>
                <Focusable
                  role="button"
                  tabIndex={busy ? -1 : 0}
                  noFocusRing
                  className="ss-btn ss-btn-danger"
                  focusClassName="ss-focus"
                  aria-label={T.removeFolderBtn}
                  aria-disabled={busy}
                  style={{ padding: "4px 0" }}
                  onClick={() => {
                    if (!busy) void onRemoveGameRoot(dir);
                  }}
                  onOKButton={(e) => {
                    e.stopPropagation();
                    if (!busy) void onRemoveGameRoot(dir);
                  }}
                >
                  <FaTrash size={9} />
                </Focusable>
              </Focusable>
            ))
          )}
          <Focusable
            role="button"
            tabIndex={busy ? -1 : 0}
            noFocusRing
            className="ss-btn"
            focusClassName="ss-focus"
            aria-disabled={busy}
            onClick={() => {
              if (!busy) void pickGameRoot();
            }}
            onOKButton={(e) => {
              e.stopPropagation();
              if (!busy) void pickGameRoot();
            }}
          >
            <FaFolderOpen size={10} />
            <span>{T.addGameFolderBtn}</span>
          </Focusable>
        </div>
      </PanelSectionRow>

      <PanelSectionRow>
        <ToggleField
          label={T.quickAccessToggle}
          description={T.quickAccessDesc}
          checked={uiSettings.sidebar_shortcut}
          onChange={onToggleSidebar}
        />
      </PanelSectionRow>

      {auth?.connected && (
        <PanelSectionRow>
          <div className="ss-card" style={{ gap: "6px" }}>
            <div style={{ fontSize: "11px", fontWeight: 700, color: "#e2e8f0" }}>{T.cloudConfigTitle}</div>
            <div style={{ fontSize: "10px", color: "#94a3b8", lineHeight: 1.35 }}>{T.cloudConfigHint}</div>
            <Focusable flow-children="row" style={{ display: "flex", gap: "6px" }}>
              <Focusable
                role="button"
                tabIndex={busy || configBusy ? -1 : 0}
                noFocusRing
                className="ss-btn ss-btn-accent"
                focusClassName="ss-focus"
                aria-disabled={busy || configBusy}
                style={{ flex: 1, fontSize: "10px", padding: "5px 6px" }}
                onClick={() => {
                  if (!busy && !configBusy) void onBackupConfig();
                }}
                onOKButton={(e) => {
                  e.stopPropagation();
                  if (!busy && !configBusy) void onBackupConfig();
                }}
              >
                <FaCloudUploadAlt size={10} />
                <span>{T.cloudConfigBackupBtn}</span>
              </Focusable>
              <Focusable
                role="button"
                tabIndex={busy || configBusy ? -1 : 0}
                noFocusRing
                className="ss-btn"
                focusClassName="ss-focus"
                aria-disabled={busy || configBusy}
                style={{ fontSize: "10px", padding: "5px 8px" }}
                onClick={() => {
                  if (!busy && !configBusy) void onListCloudConfigs();
                }}
                onOKButton={(e) => {
                  e.stopPropagation();
                  if (!busy && !configBusy) void onListCloudConfigs();
                }}
              >
                <FaSync size={9} />
                <span>{T.cloudConfigRefreshBtn}</span>
              </Focusable>
            </Focusable>

            {cloudConfigs && (
              <>
                {cloudConfigs.shared && (
                  <Focusable
                    role="button"
                    tabIndex={busy || configBusy ? -1 : 0}
                    noFocusRing
                    className="ss-btn"
                    focusClassName="ss-focus"
                    aria-disabled={busy || configBusy}
                    style={{ fontSize: "10px", padding: "5px 8px", justifyContent: "space-between" }}
                    onClick={() => {
                      if (busy || configBusy) return;
                      const sh = cloudConfigs.shared;
                      if (!sh) return;
                      showModal(
                        <ConfirmModal
                          strTitle={T.cloudConfigConfirmTitle}
                          strDescription={`${T.cloudConfigConfirmDesc}\n\n${sh.updated_by} (${formatAge(sh.updated_at_ms, isEs)}) · ★${sh.favorites.length}`}
                          onOK={() => void onRestoreConfig(undefined, true)}
                        />
                      );
                    }}
                    onOKButton={(e) => {
                      e.stopPropagation();
                      if (busy || configBusy) return;
                      const sh = cloudConfigs.shared;
                      if (!sh) return;
                      showModal(
                        <ConfirmModal
                          strTitle={T.cloudConfigConfirmTitle}
                          strDescription={`${T.cloudConfigConfirmDesc}\n\n${sh.updated_by} (${formatAge(sh.updated_at_ms, isEs)}) · ★${sh.favorites.length}`}
                          onOK={() => void onRestoreConfig(undefined, true)}
                        />
                      );
                    }}
                  >
                    <FaStar size={9} color="#facc15" />
                    <span style={{ flex: 1, textAlign: "left" }}>{T.cloudConfigRestoreSharedBtn}</span>
                    <span style={{ color: "#94a3b8" }}>{formatAge(cloudConfigs.shared.updated_at_ms, isEs)}</span>
                  </Focusable>
                )}

                {cloudConfigs.profiles.length === 0 ? (
                  <div style={{ fontSize: "10px", color: "#94a3b8" }}>{T.cloudConfigNone}</div>
                ) : (
                  cloudConfigs.profiles.map((prof) => {
                    const crossOs = prof.os.toLowerCase() !== cloudConfigs.current_os.toLowerCase();
                    const osBadge = prof.os.toLowerCase() === "windows" ? "Windows" : "SteamOS";
                    return (
                      <Focusable
                        key={prof.profile_id}
                        flow-children="row"
                        style={{ display: "grid", gridTemplateColumns: "1fr auto", gap: "6px", alignItems: "center" }}
                      >
                        <div style={{ minWidth: 0 }}>
                          <div style={{ fontSize: "10.5px", color: "#e2e8f0", fontWeight: 700, overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                            {osBadge} · {prof.device_name}
                          </div>
                          <div style={{ fontSize: "9.5px", color: "#94a3b8" }}>
                            {formatAge(prof.updated_at_ms, isEs)} · {Object.keys(prof.manual_paths).length} paths · {prof.game_roots.length} dirs · ★{prof.favorites.length}
                          </div>
                        </div>
                        <Focusable
                          role="button"
                          tabIndex={busy || configBusy ? -1 : 0}
                          noFocusRing
                          className="ss-btn"
                          focusClassName="ss-focus"
                          aria-disabled={busy || configBusy}
                          style={{ padding: "4px 8px", fontSize: "10px" }}
                          onClick={() => {
                            if (busy || configBusy) return;
                            showModal(
                              <ConfirmModal
                                strTitle={T.cloudConfigConfirmTitle}
                                strDescription={`${osBadge} · ${prof.device_name}\n\n${crossOs ? T.cloudConfigConfirmCrossOsDesc : T.cloudConfigConfirmDesc}`}
                                onOK={() => void onRestoreConfig(prof.profile_id, false)}
                              />
                            );
                          }}
                          onOKButton={(e) => {
                            e.stopPropagation();
                            if (busy || configBusy) return;
                            showModal(
                              <ConfirmModal
                                strTitle={T.cloudConfigConfirmTitle}
                                strDescription={`${osBadge} · ${prof.device_name}\n\n${crossOs ? T.cloudConfigConfirmCrossOsDesc : T.cloudConfigConfirmDesc}`}
                                onOK={() => void onRestoreConfig(prof.profile_id, false)}
                              />
                            );
                          }}
                        >
                          <FaCloudDownloadAlt size={9} />
                          <span>{T.cloudConfigRestoreBtn}</span>
                        </Focusable>
                      </Focusable>
                    );
                  })
                )}
              </>
            )}
          </div>
        </PanelSectionRow>
      )}

      {hiddenGames.length > 0 && (
        <PanelSectionRow>
          <div className="ss-card" style={{ gap: "6px" }}>
            <div style={{ fontSize: "11px", fontWeight: 700, color: "#e2e8f0" }}>{T.hiddenGamesTitle}</div>
            {hiddenGames.map((g) => (
              <Focusable
                key={g.game_id}
                flow-children="row"
                style={{ display: "grid", gridTemplateColumns: "1fr auto", gap: "6px", alignItems: "center" }}
              >
                <span style={{ fontSize: "10.5px", color: "#cbd5e1", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                  {g.name}
                </span>
                <Focusable
                  role="button"
                  tabIndex={busy ? -1 : 0}
                  noFocusRing
                  className="ss-btn"
                  focusClassName="ss-focus"
                  aria-disabled={busy}
                  style={{ padding: "4px 8px", fontSize: "10px" }}
                  onClick={() => {
                    if (!busy) void onUnhideGame(g.game_id);
                  }}
                  onOKButton={(e) => {
                    e.stopPropagation();
                    if (!busy) void onUnhideGame(g.game_id);
                  }}
                >
                  <FaEye size={9} />
                  <span>{T.unhideGameBtn}</span>
                </Focusable>
              </Focusable>
            ))}
          </div>
        </PanelSectionRow>
      )}

      {auth && (
        <PanelSectionRow>
          <div className="ss-card" style={{ fontSize: "10.5px", color: "#94a3b8", gap: "6px" }}>
            <div>
              <strong style={{ color: "#e2e8f0" }}>{T.deviceNameLabel}:</strong> {auth.device_name}
            </div>
            <div style={{ wordBreak: "break-all" }}>
              <strong style={{ color: "#e2e8f0" }}>{T.backupsFolderLabel}:</strong> {auth.backups_dir}
            </div>
            <Focusable flow-children="row" style={{ display: "flex", gap: "5px", flexWrap: "wrap" }}>
              <Focusable
                role="button"
                tabIndex={0}
                noFocusRing
                className="ss-btn"
                focusClassName="ss-focus"
                style={{ flex: 1, fontSize: "10px", padding: "5px 6px" }}
                onClick={() => void pickBackupsFolder()}
                onOKButton={(e) => {
                  e.stopPropagation();
                  void pickBackupsFolder();
                }}
              >
                <FaFolderOpen size={9} />
                <span>{T.changeBackupsDirBtn}</span>
              </Focusable>
              {auth.custom_backups_dir && (
                <Focusable
                  role="button"
                  tabIndex={0}
                  noFocusRing
                  className="ss-btn"
                  focusClassName="ss-focus"
                  style={{ fontSize: "10px", padding: "5px 8px" }}
                  onClick={() => void onClearBackupsDir()}
                  onOKButton={(e) => {
                    e.stopPropagation();
                    void onClearBackupsDir();
                  }}
                >
                  <FaUndo size={9} />
                  <span>{T.resetBackupsDirBtn}</span>
                </Focusable>
              )}
            </Focusable>
          </div>
        </PanelSectionRow>
      )}
    </PanelSection>
  );
};
