import {CoverPicker} from "./CoverPicker";
import {useProgress,label} from "../activity";
import {exclusion} from "../automatic";
import React, { useMemo, useState } from "react";
import { FileSelectionType, openFilePicker, toaster } from "@decky/api";
import {
  ConfirmModal,
  Focusable,
  GamepadEvent,
  PanelSection,
  PanelSectionRow,
  showModal,
} from "@decky/ui";
import {
  FaArrowDown,
  FaArrowUp,
  FaCheck,
  FaClock,
  FaCloudDownloadAlt,
  FaCloudUploadAlt,
  FaEdit,
  FaEllipsisV,
  FaEyeSlash,
  FaFolderOpen,
  FaGamepad,
  FaImage,
  FaPlus,
  FaSortAmountDown,
  FaStar,
  FaSync,
  FaTrash,
  FaUndo,
} from "react-icons/fa";
import { GameRecord, SyncMode } from "../api";
import { formatAge, formatBytes, useI18n } from "../i18n";
import { ActionMenuItem, ActionMenuModal } from "./ActionMenuModal";
import { AddCustomModal } from "./AddCustomModal";
import { FilesModal } from "./FilesModal";
import { GameFoldersModal } from "./GameFoldersModal";
import { RenameGameModal } from "./RenameGameModal";

interface Props {
  games: GameRecord[];
  covers: Record<string, string>;
  gameRoots: string[];
  connected: boolean;
  refreshing: boolean;
  activeSyncId: string | null;
  queuedIds: string[];
  runningApp: { appid: string; name: string } | null;
  onRefresh: (manual?:boolean) => void;
  onOpenAccount: () => void;
  onSyncBatch: (games: GameRecord[]) => void;
  onSyncOne: (game: GameRecord, mode: SyncMode) => void;
  onRestoreBackup: (game: GameRecord) => void;
  onDeleteBackup: (gameId: string) => void;
  onSetManualPath: (gameId: string, savePath: string) => Promise<void>;
  onClearManualPath: (gameId: string) => Promise<void>;
  onAddCustomGame: (name: string, savePath: string, cloudId: string) => Promise<void>;
  onRemoveCustomGame: (gameId: string) => Promise<void>;
  onAddGameRoot: (folderPath: string) => Promise<void>;
  onRemoveGameRoot: (folderPath: string) => Promise<void>;
  onToggleFavorite: (gameId: string) => Promise<void>;
  onSetHidden: (gameId: string, hidden: boolean) => Promise<void>;
  onRenameGame: (gameId: string, newName: string, refreshCover: boolean) => Promise<void>;
  onRefreshCover: (gameId: string,image:string) => Promise<void>;
}

function normTitle(raw: string): string {
  return raw.toLowerCase().replace(/[^a-z0-9]/g, "");
}

const platforms:Record<string,string>={"azahar": "Azahar", "cemu": "Cemu", "citra": "Citra", "dolphin": "Dolphin", "duckstation": "DuckStation", "eden": "Eden", "melonds": "melonDS", "mgba": "mGBA", "pcsx2": "PCSX2", "ppsspp": "PPSSPP", "retroarch": "RetroArch", "rpcs3": "RPCS3", "ryujinx": "Ryujinx", "vita3k": "Vita3K", "yuzu": "Yuzu"};
const platform=(id:string)=>id.startsWith("eden_")?"eden":id.startsWith("emu_")?id.split("_")[1]:"";
export const GamesTab: React.FC<Props> = ({
  games,
  covers,
  gameRoots,
  connected,
  refreshing,
  activeSyncId,
  queuedIds,
  runningApp,
  onRefresh,
  onOpenAccount,
  onSyncBatch,
  onSyncOne,
  onRestoreBackup,
  onDeleteBackup,
  onSetManualPath,
  onClearManualPath,
  onAddCustomGame,
  onRemoveCustomGame,
  onAddGameRoot,
  onRemoveGameRoot,
  onToggleFavorite,
  onSetHidden,
  onRenameGame,
  onRefreshCover,
}) => {
  const { isEs, T } = useI18n();
  const progress=useProgress();
  const [filterMode, setFilterMode] = useState<string>("all");
  const [sortMode, setSortMode] = useState<"smart" | "az" | "recent">("smart");

  const nonHidden = useMemo(() => games.filter((g) => !g.is_hidden), [games]);
  const favCount = useMemo(() => nonHidden.filter((g) => g.is_favorite).length, [nonHidden]);
  const queuedSet = useMemo(() => new Set(queuedIds), [queuedIds]);

  const isRunningMatch = (g: GameRecord): boolean => {
    if (!runningApp) return false;
    const aid = runningApp.appid;
    if (aid && (String(g.steam_app_id ?? "") === aid || String(g.shortcut_app_id ?? "") === aid)) {
      return true;
    }
    const rn = normTitle(runningApp.name);
    if (rn.length >= 4) {
      if (normTitle(g.name) === rn || (g.alt_name && normTitle(g.alt_name) === rn)) {
        return true;
      }
    }
    return false;
  };

  const visibleGames = useMemo(() => {
    let list = nonHidden.filter((g) => {
      if (platforms[filterMode]) return platform(g.game_id)===filterMode;
      if (filterMode === "pending") {
        return g.planned_direction === "upload" || g.planned_direction === "download";
      }
      if (filterMode === "nopath") {
        return !g.save_path;
      }
      return true;
    });

    if (sortMode === "az") {
      list = [...list].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase()));
    } else if (sortMode === "recent") {
      list = [...list].sort((a, b) => {
        const am = Math.max(a.local?.latest_mtime_ms ?? 0, a.remote?.latest_mtime_ms ?? 0);
        const bm = Math.max(b.local?.latest_mtime_ms ?? 0, b.remote?.latest_mtime_ms ?? 0);
        return bm - am || a.name.toLowerCase().localeCompare(b.name.toLowerCase());
      });
    }

    if (runningApp) {
      const running: GameRecord[] = [];
      const rest: GameRecord[] = [];
      for (const g of list) {
        if (isRunningMatch(g)) running.push(g);
        else rest.push(g);
      }
      return [...running, ...rest];
    }
    return list;
  }, [filterMode, nonHidden, runningApp, sortMode]);

  const pendingCount = useMemo(
    () => nonHidden.filter((g) => g.planned_direction === "upload" || g.planned_direction === "download").length,
    [nonHidden]
  );
  const noPathCount = useMemo(() => nonHidden.filter((g) => !g.save_path).length, [nonHidden]);

  const pickManualFolder = async (game: GameRecord) => {
    try {
      const res = await openFilePicker(
        FileSelectionType.FOLDER,
        game.save_path || game.proton_prefix || (game.game_id.startsWith("eden_") && game.candidate_paths?.[0]?.split("/").slice(0,-2).join("/")) || "/home/deck",
        false,
        true
      );
      const chosen = res?.realpath || res?.path;
      if (chosen) {
        if (game.proton_prefix && [res.path, res.realpath].some(
          (path) => path?.replace(/\/+$/, "") === game.proton_prefix
        )) {
          toaster.toast({ title: game.name, body: T.chooseSaveSubfolder });
          return;
        }
        await onSetManualPath(game.game_id, chosen);
      }
    } catch {
      // cancelled
    }
  };

  const guardedOverwrite = (game: GameRecord, action: () => void) => {
    if (isRunningMatch(game)) {
      showModal(
        <ConfirmModal
          strTitle={T.runningWarnTitle}
          strDescription={`${game.name}\n${T.runningWarnDesc}`}
          onOK={action}
        />
      );
      return;
    }
    action();
  };

  const handlePrimaryPress = (game: GameRecord) => {
    const thisSyncBusy = (activeSyncId === game.game_id || progress?.id===game.game_id) || queuedSet.has(game.game_id);
    if (!game.save_path) {
      void pickManualFolder(game);
      return;
    }
    if (!thisSyncBusy && connected && ["upload","download"].includes(game.planned_direction)) {
      if (game.planned_direction === "download") {
        guardedOverwrite(game, () => onSyncOne(game, "auto"));
      } else {
        onSyncOne(game, "auto");
      }
      return;
    }
    openGameMenu(game);
  };

  const handleBatchConfirm = (favoritesOnly: boolean) => {
    if (favoritesOnly && favCount === 0) {
      showModal(<ConfirmModal strTitle={T.syncFavsBtn} strDescription={T.noFavsHint} bAlertDialog />);
      return;
    }
    const candidates: GameRecord[] = [];
    let up = 0;
    let down = 0;
    let ok = 0;
    for (const g of nonHidden) {
      if (!g.save_path) continue;
      if (favoritesOnly && !g.is_favorite) continue;
      if (g.planned_direction === "upload") {
        up += 1;
        candidates.push(g);
      } else if (g.planned_direction === "download") {
        down += 1;
        candidates.push(g);
      } else if (g.planned_direction === "up_to_date") {
        ok += 1;
      }
    }
    if (up + down === 0) {
      showModal(
        <ConfirmModal
          strTitle={favoritesOnly ? T.syncFavsBtn : T.syncAllBtn}
          strDescription={T.confirmSyncAllEmpty}
          bAlertDialog
        />
      );
      return;
    }
    showModal(
      <ConfirmModal
        strTitle={favoritesOnly ? `${T.syncFavsBtn} (${favCount})` : T.confirmSyncAllTitle}
        strDescription={`↑ ${T.statusUpload}: ${up}   ·   ↓ ${T.statusDownload}: ${down}   ·   ✓ ${T.statusUpToDate}: ${ok}`}
        onOK={() => onSyncBatch(candidates)}
      />
    );
  };

  const openGameMenu = (game: GameRecord) => {
    const hasSaveDir = Boolean(game.save_path);
    const thisSyncBusy = (activeSyncId === game.game_id || progress?.id===game.game_id) || queuedSet.has(game.game_id);
    const items: ActionMenuItem[] = [
      {...exclusion(game,isEs),icon:<FaSync size={11}/>},
      {
        id: "files",
        label: isEs ? "Archivos a sincronizar…" : "Files to sync…",
        icon: <FaCheck size={11} />,
        disabled: thisSyncBusy || !hasSaveDir || /^emu_[^_]+_file_/.test(game.game_id),
        onSelect: () => showModal(<FilesModal game={game} onSaved={onRefresh} />),
      },
      {
        id: "sync",
        label: game.planned_direction === "upload" ? T.statusUpload : game.planned_direction === "download" ? T.statusDownload : T.syncOneBtn,
        icon: <FaSync size={11} color="#38bdf8" />,
        disabled: thisSyncBusy || !connected || !hasSaveDir || !["upload","download"].includes(game.planned_direction),
        onSelect: () => {
          if (game.planned_direction === "download") {
            guardedOverwrite(game, () => onSyncOne(game, "auto"));
          } else {
            onSyncOne(game, "auto");
          }
        },
      },
      {
        id: "force-up",
        label: T.forceUploadBtn,
        icon: <FaCloudUploadAlt size={12} color="#7dd3fc" />,
        disabled: thisSyncBusy || !connected || !game.local,
        onSelect: () => onSyncOne(game, "force_upload"),
      },
      {
        id: "force-down",
        label: T.forceDownloadBtn,
        icon: <FaCloudDownloadAlt size={12} color="#fcd34d" />,
        disabled: thisSyncBusy || !connected || !game.remote || !hasSaveDir,
        onSelect: () => guardedOverwrite(game, () => onSyncOne(game, "force_download")),
      },
      ...(game.backup
        ? [
            {
              id: "restore",
              label: `${T.restoreBackupBtn} (${formatAge(game.backup.created_at_ms, isEs)})`,
              icon: <FaUndo size={11} color="#86efac" />,
              disabled: thisSyncBusy || !hasSaveDir,
              onSelect: () => {
                showModal(
                  <ConfirmModal
                    strTitle={T.confirmRestoreTitle}
                    strDescription={`${game.name}\n${T.confirmRestoreDesc}`}
                    onOK={() => guardedOverwrite(game, () => onRestoreBackup(game))}
                  />
                );
              },
            },
            {
              id: "del-backup",
              label: T.deleteBackupBtn,
              icon: <FaTrash size={11} color="#94a3b8" />,
              onSelect: () => onDeleteBackup(game.game_id),
            },
          ]
        : []),
      {
        id: "fav",
        label: game.is_favorite ? T.unpinFavoriteBtn : T.pinFavoriteBtn,
        icon: <FaStar size={11} color="#facc15" />,
        separatorBefore: true,
        onSelect: () => void onToggleFavorite(game.game_id),
      },
      {
        id: "rename",
        label: T.renameGameBtn,
        icon: <FaEdit size={11} color="#cbd5e1" />,
        onSelect: () => {
          showModal(
            <RenameGameModal
              initialName={game.name}
              hasCustomName={Boolean(game.has_custom_name)}
              onSave={(newName, refreshCov) => onRenameGame(game.game_id, newName, refreshCov)}
            />
          );
        },
      },
      {
        id: "cover",
        label: T.refreshCoverBtn,
        icon: <FaImage size={11} color="#93c5fd" />,
        onSelect: () => {showModal(<CoverPicker id={game.game_id} name={game.name} save={image=>onRefreshCover(game.game_id,image)} />);},
      },
      {
        id: "set-folder",
        label: T.setManualPathBtn,
        icon: <FaFolderOpen size={11} color="#cbd5e1" />,
        separatorBefore: true,
        onSelect: () => void pickManualFolder(game),
      },
      ...(game.manual_path && (game.source === "manual_override" || game.source === "emulator")
        ? [
            {
              id: "clear-folder",
              label: T.clearManualPathBtn,
              icon: <FaUndo size={11} color="#94a3b8" />,
              onSelect: () => void onClearManualPath(game.game_id),
            },
          ]
        : []),
      {
        id: "hide-game",
        label: T.hideGameBtn,
        icon: <FaEyeSlash size={11} color="#94a3b8" />,
        separatorBefore: true,
        onSelect: () => void onSetHidden(game.game_id, true),
      },
      ...(game.source === "custom_game"
        ? [
            {
              id: "remove-custom",
              label: T.removeCustomBtn,
              icon: <FaTrash size={11} />,
              tone: "destructive" as const,
              onSelect: () => void onRemoveCustomGame(game.game_id),
            },
          ]
        : []),
    ];

    showModal(
      <ActionMenuModal
        title={game.name}
        subtitle={game.game_id.startsWith("emu_") && game.alt_name ? game.alt_name.split("\n").join(" · ") : game.save_path || game.game_id}
        items={items}
      />
    );
  };

  const openFoldersModal = () => {
    showModal(
      <GameFoldersModal
        initialRoots={gameRoots}
        onAdd={onAddGameRoot}
        onRemove={onRemoveGameRoot}
      />
    );
  };

  const cycleSort = () => {
    setSortMode((prev) => (prev === "smart" ? "az" : prev === "az" ? "recent" : "smart"));
  };
  const sortLabel = sortMode === "smart" ? T.sortSmart : sortMode === "az" ? T.sortAZ : T.sortRecent;

  return (
    <PanelSection>
      {progress&&<PanelSectionRow><div className="ss-card" role="status" style={{fontSize:12,overflowWrap:"anywhere"}}>
        <FaSync className="ss-spin"/> {label(progress.stage)} · {progress.name}
      </div></PanelSectionRow>}
      {(!connected || gameRoots.length === 0) && (
        <PanelSectionRow>
          <div className="ss-card" style={{ borderColor: "rgba(56,189,248,0.28)" }}>
            <div style={{ fontSize: "11px", fontWeight: 700, color: "#7dd3fc" }}>{T.onboardingTitle}</div>
            <Focusable flow-children="row" style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: "5px" }}>
              <Focusable
                role="button"
                tabIndex={connected ? -1 : 0}
                noFocusRing
                className={`ss-btn ${connected ? "ss-btn-ok" : "ss-btn-accent"}`}
                focusClassName="ss-focus"
                aria-disabled={connected}
                style={{ fontSize: "10px", padding: "6px 4px" }}
                onClick={() => {
                  if (!connected) onOpenAccount();
                }}
                onOKButton={(e) => {
                  e.stopPropagation();
                  if (!connected) onOpenAccount();
                }}
              >
                <span>{connected ? `✓ ${T.onboardingStep1}` : T.onboardingStep1}</span>
              </Focusable>
              <Focusable
                role="button"
                tabIndex={0}
                noFocusRing
                className={`ss-btn ${gameRoots.length > 0 ? "ss-btn-ok" : ""}`}
                focusClassName="ss-focus"
                style={{ fontSize: "10px", padding: "6px 4px" }}
                onClick={openFoldersModal}
                onOKButton={(e) => {
                  e.stopPropagation();
                  openFoldersModal();
                }}
              >
                <span>{gameRoots.length > 0 ? `✓ ${T.onboardingStep2}` : T.onboardingStep2}</span>
              </Focusable>
            </Focusable>
          </div>
        </PanelSectionRow>
      )}

      <PanelSectionRow>
        <div style={{ display: "flex", flexDirection: "column", gap: "5px", width: "100%" }}>
          <Focusable
            flow-children="row"
            style={{ display: "grid", gridTemplateColumns: "1fr auto 32px", gap: "5px", width: "100%" }}
          >
            <Focusable
              role="button"
              tabIndex={!connected ? -1 : 0}
              noFocusRing
              className="ss-btn ss-btn-accent"
              focusClassName="ss-focus"
              aria-disabled={!connected}
              onClick={() => {
                if (connected) handleBatchConfirm(false);
              }}
              onOKButton={(e) => {
                e.stopPropagation();
                if (connected) handleBatchConfirm(false);
              }}
            >
              <FaSync size={10} className={activeSyncId ? "ss-spin" : undefined} />
              <span>{T.syncAllBtn}</span>
            </Focusable>

            <Focusable
              role="button"
              tabIndex={!connected ? -1 : 0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              aria-disabled={!connected}
              style={{ padding: "6px 8px" }}
              onClick={() => {
                if (connected) handleBatchConfirm(true);
              }}
              onOKButton={(e) => {
                e.stopPropagation();
                if (connected) handleBatchConfirm(true);
              }}
            >
              <FaStar size={10} color="#facc15" />
              <span>{favCount > 0 ? `${T.syncFavsBtn} (${favCount})` : T.syncFavsBtn}</span>
            </Focusable>

            <Focusable
              role="button"
              tabIndex={refreshing ? -1 : 0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              aria-label={T.refreshBtn}
              aria-disabled={refreshing}
              style={{ padding: "6px 0" }}
              onClick={() => {
                if (!refreshing) onRefresh(true);
              }}
              onOKButton={(e) => {
                e.stopPropagation();
                if (!refreshing) onRefresh(true);
              }}
            >
              <FaSync size={10} className={refreshing ? "ss-spin" : undefined} />
            </Focusable>
          </Focusable>

          <Focusable
            flow-children="row"
            style={{ display: "grid", gridTemplateColumns: "1fr 1fr auto", gap: "5px", width: "100%" }}
          >
            <Focusable
              role="button"
              tabIndex={0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              onClick={openFoldersModal}
              onOKButton={(e) => {
                e.stopPropagation();
                openFoldersModal();
              }}
            >
              <FaFolderOpen size={10} />
              <span>
                {T.gameFoldersBtn}
                {gameRoots.length > 0 ? ` (${gameRoots.length})` : ""}
              </span>
            </Focusable>

            <Focusable
              role="button"
              tabIndex={0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              onClick={() => showModal(<AddCustomModal onSave={onAddCustomGame} />)}
              onOKButton={(e) => {
                e.stopPropagation();
                showModal(<AddCustomModal onSave={onAddCustomGame} />);
              }}
            >
              <FaPlus size={10} />
              <span>{T.addCustomBtn}</span>
            </Focusable>

            <Focusable
              role="button"
              tabIndex={0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              style={{ padding: "6px 7px", fontSize: "10px" }}
              onClick={cycleSort}
              onOKButton={(e) => {
                e.stopPropagation();
                cycleSort();
              }}
            >
              <FaSortAmountDown size={9} />
              <span>{sortLabel}</span>
            </Focusable>
          </Focusable>
        </div>
      </PanelSectionRow>

      <PanelSectionRow>
        <Focusable
          flow-children="row"
          className="ss-seg"
          style={{ gridTemplateColumns: "1fr 1fr 1fr" }}
        >
          {([
            { id: "all" as const, label: `${T.filterAll} (${nonHidden.length})` },
            { id: "pending" as const, label: `${T.filterPending} (${pendingCount})` },
            ...Object.entries(platforms).filter(([id])=>nonHidden.some(g=>platform(g.game_id)===id)).map(([id,label])=>({id,label})),
            { id: "nopath" as const, label: `${T.filterNoPath} (${noPathCount})` },
          ]).map((f) => (
            <Focusable
              key={f.id}
              role="button"
              tabIndex={0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              aria-pressed={filterMode === f.id}
              style={{ padding: "4px 4px", fontSize: "10px", border: "none" }}
              onClick={() => setFilterMode(f.id)}
              onOKButton={(e) => {
                e.stopPropagation();
                setFilterMode(f.id);
              }}
            >
              <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{f.label}</span>
            </Focusable>
          ))}
        </Focusable>
      </PanelSectionRow>

      {visibleGames.length === 0 ? (
        <PanelSectionRow>
          <div className="ss-card" style={{ padding: "16px 10px", textAlign: "center", color: "#94a3b8", fontSize: "11.5px" }}>
            {T.noGames}
          </div>
        </PanelSectionRow>
      ) : (
        <div style={{ display: "flex", flexDirection: "column", gap: "6px", paddingTop: "3px" }}>
          {visibleGames.map((game) => {
            const running = isRunningMatch(game);
            const isSyncingThis = (activeSyncId === game.game_id || progress?.id===game.game_id);
            const isQueued = queuedSet.has(game.game_id);
            const coverSrc = covers[game.game_id];

            const dirMeta = progress?.id===game.game_id
              ? {label:label(progress.stage),color:"#93c5fd",bg:"#1e3a5f",icon:<FaSync className="ss-spin" size={9}/>}
              : isQueued
              ? { label: T.queuedBadge, color: "#fde047", bg: "rgba(234,179,8,0.18)", icon: <FaClock size={8} /> }
              : game.planned_direction === "up_to_date"
                ? { label: T.statusUpToDate, color: "#86efac", bg: "rgba(34,197,94,0.18)", icon: <FaCheck size={8} /> }
                : game.planned_direction === "upload"
                  ? { label: T.statusUpload, color: "#7dd3fc", bg: "rgba(56,189,248,0.2)", icon: <FaArrowUp size={8} /> }
                  : game.planned_direction === "download"
                    ? { label: T.statusDownload, color: "#d8b4fe", bg: "rgba(168,85,247,0.2)", icon: <FaArrowDown size={8} /> }
                    : game.planned_direction === "conflict"
                      ? { label: isEs ? "Ambas cambiaron" : "Both changed", color: "#fdba74", bg: "#713f12", icon: "!" }
                      : game.planned_direction === "unverified"
                        ? { label: isEs ? "Sin verificar" : "Unverified", color: "#fde047", bg: "#59440f", icon: "?" }
                        : { label: game.save_path ? T.statusNoSave : isEs ? "Sin ruta" : "No folder", color: "#94a3b8", bg: "rgba(100,116,139,0.2)", icon: null };

            const localText = game.local
              ? `${T.localLabel} ${formatAge(game.local.latest_mtime_ms, isEs)}`
              : `${T.localLabel} —`;
            const cloudText = game.remote
              ? `↑ ${formatAge(game.remote.uploaded_at_ms, isEs)} · ${game.remote.device_name}`
              : `${T.cloudLabel} —`;
            const metaLine = `${cloudText} · ${localText}${game.backup ? " · ✓" : ""}`;

            return (
              <Focusable
                key={game.game_id}
                role="button"
                tabIndex={0}
                noFocusRing
                className={`ss-card-btn ${running ? "ss-running" : ""}`}
                focusClassName="ss-focus"
                onOKActionDescription={!game.save_path ? T.chooseFolderShort
                  : game.planned_direction === "upload" ? T.statusUpload
                  : game.planned_direction === "download" ? T.statusDownload : T.optionsHint}
                onMenuActionDescription={T.optionsHint}
                onSecondaryActionDescription={game.is_favorite ? T.unpinFavoriteBtn : T.pinFavoriteBtn}
                onClick={() => handlePrimaryPress(game)}
                onOKButton={(e: GamepadEvent) => {
                  e.stopPropagation();
                  handlePrimaryPress(game);
                }}
                onMenuButton={(e: GamepadEvent) => {
                  e.stopPropagation();
                  openGameMenu(game);
                }}
                onSecondaryButton={(e: GamepadEvent) => {
                  e.stopPropagation();
                  void onToggleFavorite(game.game_id);
                }}
              >
                <div
                  style={{
                    position: "relative",
                    width: "42px",
                    height: "58px",
                    borderRadius: "6px",
                    overflow: "hidden",
                    flexShrink: 0,
                    background: "rgba(15, 23, 42, 0.9)",
                    border: "1px solid rgba(255, 255, 255, 0.1)",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                  }}
                >
                  {coverSrc ? (
                    <img
                      src={coverSrc}
                      alt=""
                      style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }}
                    />
                  ) : (
                    <FaGamepad size={15} color="#64748b" />
                  )}
                  {isSyncingThis && (
                    <div
                      style={{
                        position: "absolute",
                        inset: 0,
                        background: "rgba(11, 15, 23, 0.72)",
                        display: "flex",
                        alignItems: "center",
                        justifyContent: "center",
                      }}
                    >
                      <FaSync size={14} color="#38bdf8" className="ss-spin" />
                    </div>
                  )}
                </div>

                <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: "4px" }}>
                  <div style={{ display: "flex", alignItems: "center", gap: "5px" }}>
                    {game.is_favorite && <FaStar size={10} color="#facc15" style={{ flexShrink: 0 }} />}
                    <span
                      style={{
                        fontSize: "12px",
                        fontWeight: 700,
                        color: "#f8fafc",
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {game.game_id.startsWith("eden_") && !game.name.startsWith("Eden · ") ? "Eden · " : ""}{game.name}
                    </span>
                  </div>

                  <div style={{ display: "flex", alignItems: "center", gap: "6px", flexWrap: "nowrap" }}>
                    {running && (
                      <span
                        style={{
                          fontSize: "9px",
                          fontWeight: 800,
                          padding: "1px 5px",
                          borderRadius: "4px",
                          background: "rgba(34,197,94,0.22)",
                          color: "#86efac",
                          flexShrink: 0,
                        }}
                      >
                        ● {T.runningNowBadge}
                      </span>
                    )}
                    <span
                      style={{
                        display: "inline-flex",
                        alignItems: "center",
                        gap: "3px",
                        fontSize: "9.5px",
                        fontWeight: 700,
                        padding: "1px 6px",
                        borderRadius: "5px",
                        background: dirMeta.bg,
                        color: dirMeta.color,
                        flexShrink: 0,
                      }}
                    >
                      {dirMeta.icon}
                      <span>{dirMeta.label}</span>
                    </span>
                    <span
                      style={{
                        fontSize: "10px",
                        color: "#94a3b8",
                        overflow: "hidden",
                        textOverflow: "ellipsis",
                        whiteSpace: "nowrap",
                      }}
                    >
                      {game.local ? formatBytes(game.local.total_bytes) : game.remote ? formatBytes(game.remote.total_bytes) : ""}
                    </span>
                  </div>

                  <div
                    style={{
                      fontSize: "10px",
                      color: "#cbd5e1",
                      opacity: 0.86,
                      overflow: "hidden",
                      textOverflow: "ellipsis",
                      whiteSpace: "nowrap",
                    }}
                  >
                    {metaLine}
                  </div>
                </div>

                <div
                  role="button"
                  aria-label={T.optionsHint}
                  onClick={(e) => {
                    e.stopPropagation();
                    openGameMenu(game);
                  }}
                  style={{
                    width: "22px",
                    height: "36px",
                    display: "flex",
                    alignItems: "center",
                    justifyContent: "center",
                    color: "#94a3b8",
                    flexShrink: 0,
                  }}
                >
                  <FaEllipsisV size={11} />
                </div>
              </Focusable>
            );
          })}
        </div>
      )}
    </PanelSection>
  );
};
