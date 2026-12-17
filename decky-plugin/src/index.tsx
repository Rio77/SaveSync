import {Activity,label} from "./activity";
import {AutoPanel,start,automate,remember} from "./automatic";
import React, { useCallback, useEffect, useRef, useState } from "react";
import { tabsHook, toaster } from "@decky/api";
import { Focusable, GamepadButton, GamepadEvent, Navigation, QuickAccessTab, Router, definePlugin } from "@decky/ui";
import { FaCloud, FaGamepad, FaUserCog } from "react-icons/fa";
import {
  AuthState,
  CloudConfigOverview,
  CloudStorageInfo,
  GameRecord,
  SyncDirection,
  SyncMode,
  SyncOutcome,
  UiSettings,
  addCustomGame,
  addGameRoot,
  backupConfigCloud,
  cancelAuth,
  clearBackupsDir,
  clearManualPath,
  deleteCloudGame,
  deleteLocalBackup,
  disconnectCloud,
  fetchCovers,
  getCloudStorage,
  getStatus,
  getUiSettings,
  listCloudConfigs,
  loadLocalCovers,
  refreshCover,
  removeCustomGame,
  removeGameRoot,
  renameGame,
  restoreBackup,
  restoreConfigCloud,
  saveUiSettings,
  scanGames,
  setBackupsDir,
  setHidden,
  setManualPath,
  startAuth,
  syncGame,
  toggleFavorite,
} from "./api";
import { AccountTab } from "./components/AccountTab";
import { CloudTab } from "./components/CloudTab";
import { GamesTab } from "./components/GamesTab";
import { KeyBadge, SaveSyncStyles } from "./components/ui";
import { T, syncSteamLanguage, useI18n } from "./i18n";

const SAVESYNC_QAM_TAB_ID = 0x535359;
let sidebarTabRegistered = false;

import logo from "./logo";
const SaveSyncBrandIcon: React.FC<{size?: number}> = ({size=22}) => <img src={logo} width={size} height={size} alt="SaveSync" />;
const SAVESYNC_CLOUD_PATH =
  "M17.5 52h30.5c7.2 0 13-5.6 13-12.6 0-6.5-4.9-11.8-11.2-12.5C47.3 17.6 39.2 11 29.8 11c-10.1 0-18.3 7.6-19.3 17.4C5.2 29.8 2 34.4 2 40c0 6.6 5.4 12 12 12h3.5z";
const SAVESYNC_ARROWS_PATH =
  "M24.2 35.8a8.4 8.4 0 0 1 13.4-2.8l1.7-1.9 1.6 6.4-6.5-.8 1.5-1.7a5.6 5.6 0 0 0-9.1 1.9l-2.6-1.1zm15.6 3.4a8.4 8.4 0 0 1-13.4 2.8l-1.7 1.9-1.6-6.4 6.5.8-1.5 1.7a5.6 5.6 0 0 0 9.1-1.9l2.6 1.1z";

const SaveSyncMonoIcon: React.FC<{ size?: number }> = ({ size = 20 }) => (
  <svg width={size} height={size} viewBox="0 0 64 64" fill="none" style={{ flexShrink: 0, display: "block" }}>
    <path d={`${SAVESYNC_CLOUD_PATH} ${SAVESYNC_ARROWS_PATH}`} fill="currentColor" fillRule="evenodd" />
  </svg>
);



interface DeckyTabsHookLike {
  tabs?: Array<{ id: QuickAccessTab | number }>;
  qamState?: { _tabs?: Array<{ id: QuickAccessTab | number }> };
  add: (tab: { id: QuickAccessTab | number; title: React.ReactNode; content: React.ReactNode; icon: React.ReactNode }) => void;
  removeById: (id: QuickAccessTab | number) => void;
}

interface SyncQueueJob {
  game: GameRecord;
  mode: SyncMode;
  restore?: boolean;
}

function smartSortGames(list: GameRecord[]): GameRecord[] {
  const rank = (d: SyncDirection) => (d === "upload" || d === "download" ? 0 : d === "up_to_date" ? 1 : 2);
  return [...list].sort((a, b) => {
    const ah = Boolean(a.is_hidden);
    const bh = Boolean(b.is_hidden);
    if (ah !== bh) return ah ? 1 : -1;
    const af = Boolean(a.is_favorite);
    const bf = Boolean(b.is_favorite);
    if (af !== bf) return bf ? 1 : -1;
    const dr = rank(a.planned_direction) - rank(b.planned_direction);
    if (dr !== 0) return dr;
    return a.name.toLowerCase().localeCompare(b.name.toLowerCase());
  });
}

function resolveTabsHook(): DeckyTabsHookLike | null {
  const candidates: unknown[] = [
    tabsHook,
    (window as unknown as { __TABS_HOOK_INSTANCE?: unknown }).__TABS_HOOK_INSTANCE,
    (window as unknown as { DeckyPluginLoader?: { tabsHook?: unknown } }).DeckyPluginLoader?.tabsHook,
  ];
  for (const c of candidates) {
    if (
      c &&
      typeof (c as DeckyTabsHookLike).add === "function" &&
      typeof (c as DeckyTabsHookLike).removeById === "function"
    ) {
      return c as DeckyTabsHookLike;
    }
  }
  return null;
}

function syncSidebarShortcut(enabled: boolean): boolean {
  try {
    const hook = resolveTabsHook();
    if (!hook) return false;
    const list = Array.isArray(hook.tabs) ? hook.tabs : Array.isArray(hook.qamState?._tabs) ? hook.qamState._tabs : null;
    if (enabled) {
      if (list?.some((t) => t?.id === SAVESYNC_QAM_TAB_ID)) {
        sidebarTabRegistered = true;
        return true;
      }
      hook.add({
        id: SAVESYNC_QAM_TAB_ID,
        title: T.title,
        content: <Content />,
        icon: <SaveSyncMonoIcon size={20} />,
      });
      sidebarTabRegistered = list ? list.some((t) => t?.id === SAVESYNC_QAM_TAB_ID) : true;
      return sidebarTabRegistered;
    }
    if (sidebarTabRegistered || list?.some((t) => t?.id === SAVESYNC_QAM_TAB_ID)) {
      hook.removeById(SAVESYNC_QAM_TAB_ID);
    }
    sidebarTabRegistered = false;
    return false;
  } catch {
    sidebarTabRegistered = false;
    return false;
  }
}

const Content: React.FC = () => {
  const { T: strings } = useI18n();
  const [tab, setTab] = useState<"games" | "cloud" | "account">("games");
  const [auth, setAuth] = useState<AuthState | null>(null);
  const [uiSettings, setUiSettings] = useState<UiSettings>({ sidebar_shortcut: false });
  const [games, setGames] = useState<GameRecord[]>([]);
  useEffect(()=>{if(games.length)remember(games)},[games]);
  const [covers, setCovers] = useState<Record<string, string>>({});
  const [cloud, setCloud] = useState<CloudStorageInfo | null>(null);
  const [cloudConfigs, setCloudConfigs] = useState<CloudConfigOverview | null>(null);
  const [configBusy, setConfigBusy] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const cloudConfigsLoadedRef = useRef(false);

  useEffect(() => {
    if (tab === "account" && auth?.connected && !cloudConfigsLoadedRef.current) {
      cloudConfigsLoadedRef.current = true;
      setConfigBusy(true);
      void listCloudConfigs()
        .then((ov) => setCloudConfigs(ov))
        .catch(() => undefined)
        .finally(() => setConfigBusy(false));
    }
  }, [tab, auth?.connected]);
  const [activeSyncId, setActiveSyncId] = useState<string | null>(null);
  const [queuedIds, setQueuedIds] = useState<string[]>([]);
  const [runningApp, setRunningApp] = useState<{ appid: string; name: string } | null>(null);

  const tabNodes = useRef<Record<string, HTMLDivElement | null>>({});
  const openedUrlRef = useRef<string | null>(null);
  const coversFetchingRef = useRef(false);
  const queueRef = useRef<SyncQueueJob[]>([]);
  const drainingRef = useRef(false);
  const activeIdRef = useRef<string | null>(null);

  useEffect(() => {
    void syncSteamLanguage();
    try {
      const app = Router.MainRunningApp;
      if (app?.appid) {
        setRunningApp({
          appid: String(app.appid),
          name: String(app.display_name || ""),
        });
      }
    } catch {
      // ignore outside Steam UI
    }
  }, []);

  const visibilityRef=React.useRef<HTMLDivElement>(null);
  const refresh = useCallback(async (fetchCloud = false, event?: "startup"|"refresh") => {
    setRefreshing(true);
    try {
      const [st, cfg, gList] = await Promise.all([
        getStatus(),
        getUiSettings(),
        scanGames(),
      ]);
      setAuth(st);
      setUiSettings(cfg);
      setGames(gList);
      remember(gList);
      if(event) void automate(event);
      const localItems = gList
        .filter((g) => Boolean(g.cover_path))
        .map((g) => ({ game_id: g.game_id, cover_path: String(g.cover_path) }));
      if (localItems.length > 0) {
        void loadLocalCovers(localItems)
          .then((loaded) => {
            if (loaded && Object.keys(loaded).length > 0) {
              setCovers((prev) => ({ ...prev, ...loaded }));
            }
          })
          .catch(() => undefined);
      }
      if (gList.some((g) => !g.is_hidden && !g.cover_path) && !coversFetchingRef.current) {
        coversFetchingRef.current = true;
        void fetchCovers(false)
          .then((fetched) => {
            if (fetched && Object.keys(fetched).length > 0) {
              setCovers((prev) => ({ ...prev, ...fetched }));
            }
          })
          .catch(() => undefined)
          .finally(() => {
            coversFetchingRef.current = false;
          });
      }
      if (cfg.sidebar_shortcut && !sidebarTabRegistered) {
        syncSidebarShortcut(true);
      }
      if (fetchCloud && st.connected) {
        const cInfo = await getCloudStorage();
        setCloud(cInfo);
      }
    } catch (e) {
      toaster.toast({ title: T.title, body: String(e) });
    } finally {
      setRefreshing(false);
    }
  }, []);

  useEffect(() => {
    const listener=(e:Event)=>{
      const out=(e as CustomEvent<SyncOutcome>).detail;
      setGames(prev=>smartSortGames(prev.map(g=>g.game_id===out.game_id?{
        ...g,local:out.local,remote:out.remote,backup:out.backup,planned_direction:out.next_direction
      }:g)));
    };
    window.addEventListener("savesync-games",listener);
    const node=visibilityRef.current;
    let visible=false;
    let intersects=false;
    const check=()=>{
      const shown=intersects&&!document.hidden&&!!node&&node.getClientRects().length>0;
      if(shown&&!visible)void refresh(false,"startup");
      visible=shown;
    };
    const observer=new IntersectionObserver(entries=>{
      intersects=entries.some(e=>e.isIntersecting);
      check();
    });
    if(node)observer.observe(node);
    document.addEventListener("visibilitychange",check);
    return ()=>{document.removeEventListener("visibilitychange",check);observer.disconnect();window.removeEventListener("savesync-games",listener);};
  }, [refresh]);

  useEffect(() => {
    if (!auth?.auth_in_progress) {
      openedUrlRef.current = null;
      return;
    }
    if (auth.auth_url && openedUrlRef.current !== auth.auth_url) {
      openedUrlRef.current = auth.auth_url;
      try {
        Navigation.NavigateToExternalWeb(auth.auth_url);
      } catch {
        // user can click button
      }
    }
    const id = window.setInterval(() => {
      void getStatus().then((st) => {
        setAuth(st);
        if (!st.auth_in_progress) {
          void refresh(st.connected);
        }
      });
    }, 1000);
    return () => window.clearInterval(id);
  }, [auth?.auth_in_progress, auth?.auth_url, refresh]);

  const drainQueue = useCallback(async () => {
    if (drainingRef.current) return;
    drainingRef.current = true;
    try {
      while (queueRef.current.length > 0) {
        const job = queueRef.current.shift()!;
        setQueuedIds(queueRef.current.map((j) => j.game.game_id));
        activeIdRef.current = job.game.game_id;
        setActiveSyncId(job.game.game_id);
        try {
          const out = job.restore
            ? await restoreBackup(job.game.game_id, job.game.save_path || null, job.game.name)
            : await syncGame(job.game.game_id, job.mode, job.game.save_path || null, job.game.name, job.game.planned_direction);
          if ("error" in out) {
            toaster.toast({ title: job.game.name, body: out.error });
            continue;
          }
          setGames((prev) =>
            smartSortGames(
              prev.map((g) => {
                if (g.game_id !== job.game.game_id) return g;
                const local = out.local;
                const remote = job.restore ? g.remote : out.remote;
                const backup = out.backup ?? g.backup;
                return {
                  ...g,
                  local,
                  remote,
                  backup,
                  planned_direction: job.restore ? "unverified" : out.next_direction,
                };
              })
            )
          );
          if (job.restore) await refresh(false);
          toaster.toast({ title: out.name, body: label(job.restore?"restored":out.replaced?out.direction+"ed":out.direction) });
        } catch (e) {
          toaster.toast({ title: job.game.name, body: String(e) });
        }
      }
    } finally {
      activeIdRef.current = null;
      setActiveSyncId(null);
      setQueuedIds([]);
      drainingRef.current = false;
    }
  }, [refresh]);

  const enqueueJobs = useCallback(
    (jobs: SyncQueueJob[]) => {
      let added = 0;
      for (const job of jobs) {
        const gid = job.game.game_id;
        if (activeIdRef.current === gid || queueRef.current.some((q) => q.game.game_id === gid)) {
          continue;
        }
        queueRef.current.push(job);
        added += 1;
      }
      if (added > 0) {
        setQueuedIds(queueRef.current.map((j) => j.game.game_id));
        if (drainingRef.current) {
          toaster.toast({ title: T.title, body: `${T.toastQueued} (${queueRef.current.length})` });
        }
        void drainQueue();
      }
    },
    [drainQueue]
  );

  const runAction = async (fn: () => Promise<void>, refreshAfter = true, refreshCloud = false) => {
    try {
      await fn();
      if (refreshAfter) {
        await refresh(refreshCloud);
      }
    } catch (e) {
      toaster.toast({ title: T.title, body: String(e) });
    }
  };

  const handleRootButtonDown = (evt: GamepadEvent) => {
    const btn = evt.detail?.button;
    if (btn === GamepadButton.BUMPER_LEFT || btn === GamepadButton.BUMPER_RIGHT) {
      evt.stopPropagation();
      const order = ["games", "cloud", "account"] as const;
      const next = order[(order.indexOf(tab) + (btn === GamepadButton.BUMPER_LEFT ? 2 : 1)) % 3];
      setTab(next);
      tabNodes.current[next]?.focus();
      if (next === "cloud" && auth?.connected && !cloud) {
        void refresh(true);
      }
    }
  };

  return (
    <Focusable onButtonDown={handleRootButtonDown}>
      <SaveSyncStyles />
      <div ref={visibilityRef} style={{ padding: "4px 12px 2px", display: "flex", flexDirection: "column", gap: "7px" }}>
        <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px" }}>
          <div style={{ display: "flex", alignItems: "center", gap: "6px" }}>
            <SaveSyncBrandIcon size={36} />
            <span style={{ fontSize: "13px", fontWeight: 800, color: "#f8fafc" }}>{strings.title}</span>
            <span
              style={{
                fontSize: "9px",
                fontWeight: 800,
                padding: "1px 6px",
                borderRadius: "999px",
                background: auth?.connected ? "rgba(34,197,94,0.2)" : "rgba(245,158,11,0.2)",
                color: auth?.connected ? "#86efac" : "#fde047",
              }}
            >
              {auth?.connected ? strings.connectedBadge : strings.disconnectedBadge}
            </span>
          </div>
          <div style={{ display: "flex", gap: "3px" }}>
            <KeyBadge label="L1" />
            <KeyBadge label="R1" />
          </div>
        </div>

        <Focusable flow-children="row" className="ss-seg" style={{ gridTemplateColumns: "repeat(3, minmax(0, 1fr))" }}>
          {([
            { id: "games" as const, label: `${strings.tabGames} (${games.filter((g) => !g.is_hidden).length})`, icon: <FaGamepad size={10} /> },
            { id: "cloud" as const, label: strings.tabCloud, icon: <FaCloud size={10} /> },
            { id: "account" as const, label: strings.tabAccount, icon: <FaUserCog size={10} /> },
          ]).map((t) => (
            <Focusable
              key={t.id}
              ref={(el) => {
                tabNodes.current[t.id] = el;
              }}
              role="button"
              tabIndex={0}
              noFocusRing
              className="ss-btn"
              focusClassName="ss-focus"
              aria-pressed={tab === t.id}
              style={{ padding: "6px 4px", fontSize: "10.5px" }}
              onClick={() => {
                setTab(t.id);
                if (t.id === "cloud" && auth?.connected) void refresh(true);
              }}
              onOKButton={(e) => {
                e.stopPropagation();
                setTab(t.id);
                if (t.id === "cloud" && auth?.connected) void refresh(true);
              }}
            >
              {t.icon}
              <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>{t.label}</span>
            </Focusable>
          ))}
        </Focusable>
      </div>

      {tab === "games" ? (
        <GamesTab
          games={games}
          covers={covers}
          gameRoots={auth?.game_roots ?? []}
          connected={Boolean(auth?.connected)}
          refreshing={refreshing}
          activeSyncId={activeSyncId}
          queuedIds={queuedIds}
          runningApp={runningApp}
          onRefresh={(manual) => void refresh(false,manual?"refresh":undefined)}
          onOpenAccount={() => setTab("account")}
          onSyncBatch={(list) => enqueueJobs(list.map((game) => ({ game, mode: "auto" })))}
          onSyncOne={(game, mode: SyncMode) => enqueueJobs([{ game, mode }])}
          onRestoreBackup={(game) => enqueueJobs([{ game, mode: "auto", restore: true }])}
          onDeleteBackup={(gid) => {
            setGames((prev) => prev.map((g) => (g.game_id === gid ? { ...g, backup: null } : g)));
            void runAction(async () => {
              await deleteLocalBackup(gid);
              toaster.toast({ title: T.title, body: T.toastBackupDeleted });
            }, false);
          }}
          onSetManualPath={async (gid, dir) =>
            runAction(async () => {
              await setManualPath(gid, dir);
              toaster.toast({ title: T.title, body: T.toastPathUpdated });
            })
          }
          onClearManualPath={async (gid) =>
            runAction(async () => {
              await clearManualPath(gid);
            })
          }
          onAddCustomGame={async (name, dir, cid) =>
            runAction(async () => {
              await addCustomGame(name, dir, cid);
              toaster.toast({ title: T.title, body: name });
            })
          }
          onRemoveCustomGame={async (gid) => {
            setGames((prev) => prev.filter((g) => g.game_id !== gid));
            await runAction(async () => {
              await removeCustomGame(gid);
            }, false);
          }}
          onAddGameRoot={async (dir) =>
            runAction(async () => {
              await addGameRoot(dir);
              toaster.toast({ title: T.title, body: T.toastFolderAdded });
            })
          }
          onRemoveGameRoot={async (dir) =>
            runAction(async () => {
              await removeGameRoot(dir);
              toaster.toast({ title: T.title, body: T.toastFolderRemoved });
            })
          }
          onToggleFavorite={async (gid) => {
            setGames((prev) =>
              smartSortGames(
                prev.map((g) => (g.game_id === gid ? { ...g, is_favorite: !g.is_favorite } : g))
              )
            );
            try {
              await toggleFavorite(gid);
            } catch (e) {
              setGames((prev) =>
                smartSortGames(
                  prev.map((g) => (g.game_id === gid ? { ...g, is_favorite: !g.is_favorite } : g))
                )
              );
              toaster.toast({ title: T.title, body: String(e) });
            }
          }}
          onSetHidden={async (gid, hidden) => {
            setGames((prev) =>
              smartSortGames(prev.map((g) => (g.game_id === gid ? { ...g, is_hidden: hidden } : g)))
            );
            try {
              await setHidden(gid, hidden);
            } catch (e) {
              setGames((prev) =>
                smartSortGames(prev.map((g) => (g.game_id === gid ? { ...g, is_hidden: !hidden } : g)))
              );
              toaster.toast({ title: T.title, body: String(e) });
            }
          }}
          onRenameGame={async (gid, newName, alsoRefreshCover) => {
            const clean = newName.trim();
            if (!clean) {
              await runAction(async () => {
                await renameGame(gid, "");
              }, true);
              return;
            }
            setGames((prev) =>
              smartSortGames(
                prev.map((g) =>
                  g.game_id === gid ? { ...g, name: clean, alt_name: null, has_custom_name: true } : g
                )
              )
            );
            try {
              await renameGame(gid, clean);
              if (alsoRefreshCover) {
                const res = await refreshCover(gid);
                if (res?.cover_data_url) {
                  setCovers((prev) => ({ ...prev, [gid]: String(res.cover_data_url) }));
                  toaster.toast({ title: T.title, body: T.toastCoverUpdated });
                } else {
                  toaster.toast({ title: T.title, body: T.toastCoverMissing });
                }
              }
            } catch (e) {
              toaster.toast({ title: T.title, body: String(e) });
            }
          }}
          onRefreshCover={async (gid,image) =>
            runAction(async () => {
              const res = {cover_data_url:image};
              if (res?.cover_data_url) {
                setCovers((prev) => ({ ...prev, [gid]: String(res.cover_data_url) }));
                toaster.toast({ title: T.title, body: T.toastCoverUpdated });
              } else {
                toaster.toast({ title: T.title, body: T.toastCoverMissing });
              }
            }, false)
          }
        />
      ) : tab === "cloud" ? (
        <CloudTab
          connected={Boolean(auth?.connected)}
          busy={refreshing}
          cloud={cloud}
          covers={covers}
          onRefresh={() => void runAction(async () => {}, true, true)}
          onDeleteCloudGame={(gid) => {
            setCloud((prev) =>
              prev
                ? {
                    ...prev,
                    games: prev.games.filter((g) => g.game_id !== gid),
                  }
                : null
            );
            setGames((prev) =>
              prev.map((g) =>
                g.game_id === gid
                  ? {
                      ...g,
                      remote: null,
                      planned_direction: g.local ? "upload" : "no_save_found",
                    }
                  : g
              )
            );
            void runAction(async () => {
              await deleteCloudGame(gid);
              toaster.toast({ title: T.title, body: T.toastCloudDeleted });
            }, false);
          }}
        />
      ) : (
        <><AutoPanel/><Activity/><AccountTab
          auth={auth}
          gameRoots={auth?.game_roots ?? []}
          hiddenGames={games.filter((g) => Boolean(g.is_hidden))}
          uiSettings={uiSettings}
          cloudConfigs={cloudConfigs}
          configBusy={configBusy}
          busy={refreshing}
          onStartAuth={() =>
            void runAction(async () => {
              await startAuth();
            })
          }
          onCancelAuth={() =>
            void runAction(async () => {
              await cancelAuth();
            })
          }
          onDisconnect={() =>
            void runAction(async () => {
              await disconnectCloud();
              setCloud(null);
              setCloudConfigs(null);
              cloudConfigsLoadedRef.current = false;
            })
          }
          onToggleSidebar={(val) =>
            void saveUiSettings({ sidebar_shortcut: val }).then((updated) => {
              setUiSettings(updated);
              syncSidebarShortcut(updated.sidebar_shortcut);
              toaster.toast({
                title: T.title,
                body: updated.sidebar_shortcut ? T.toastQuickAccessOn : T.toastQuickAccessOff,
              });
            })
          }
          onAddGameRoot={async (dir) =>
            runAction(async () => {
              await addGameRoot(dir);
              toaster.toast({ title: T.title, body: T.toastFolderAdded });
            })
          }
          onRemoveGameRoot={async (dir) =>
            runAction(async () => {
              await removeGameRoot(dir);
              toaster.toast({ title: T.title, body: T.toastFolderRemoved });
            })
          }
          onSetBackupsDir={async (dir) =>
            runAction(async () => {
              const res = await setBackupsDir(dir);
              setAuth((prev) =>
                prev ? { ...prev, backups_dir: res.backups_dir, custom_backups_dir: res.backups_dir } : prev
              );
              toaster.toast({ title: T.title, body: T.toastBackupsDirUpdated });
            })
          }
          onClearBackupsDir={async () =>
            runAction(async () => {
              const res = await clearBackupsDir();
              setAuth((prev) =>
                prev ? { ...prev, backups_dir: res.backups_dir, custom_backups_dir: null } : prev
              );
              toaster.toast({ title: T.title, body: T.toastBackupsDirUpdated });
            })
          }
          onUnhideGame={async (gid) => {
            setGames((prev) =>
              smartSortGames(prev.map((g) => (g.game_id === gid ? { ...g, is_hidden: false } : g)))
            );
            try {
              await setHidden(gid, false);
            } catch (e) {
              toaster.toast({ title: T.title, body: String(e) });
            }
          }}
          onBackupConfig={async () => {
            setConfigBusy(true);
            try {
              await backupConfigCloud();
              const ov = await listCloudConfigs();
              setCloudConfigs(ov);
              toaster.toast({ title: T.title, body: T.toastConfigBackedUp });
            } catch (e) {
              toaster.toast({ title: T.title, body: String(e) });
            } finally {
              setConfigBusy(false);
            }
          }}
          onListCloudConfigs={async () => {
            setConfigBusy(true);
            try {
              const ov = await listCloudConfigs();
              setCloudConfigs(ov);
            } catch (e) {
              toaster.toast({ title: T.title, body: String(e) });
            } finally {
              setConfigBusy(false);
            }
          }}
          onRestoreConfig={async (profileId, sharedOnly) => {
            setConfigBusy(true);
            try {
              const out = await restoreConfigCloud(profileId ?? "", Boolean(sharedOnly));
              toaster.toast({ title: T.title, body: `${T.toastConfigRestored} (${out.profile_name})` });
              await refresh(false);
            } catch (e) {
              toaster.toast({ title: T.title, body: String(e) });
            } finally {
              setConfigBusy(false);
            }
          }}
        /></>
      )}
    </Focusable>
  );
};

export default definePlugin(() => {
  const stop=start();
  void syncSteamLanguage();
  void getUiSettings()
    .then((cfg) => syncSidebarShortcut(Boolean(cfg.sidebar_shortcut)))
    .catch(() => undefined);

  return {
    name: T.title,
    version: "1.6.0-alpha.5",
    icon: <SaveSyncMonoIcon size={18} />,
    content: <Content />,
    onDismount() {
      stop();
      syncSidebarShortcut(false);
    },
  };
});
