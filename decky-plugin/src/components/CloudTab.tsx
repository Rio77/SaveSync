import React from "react";
import { ConfirmModal, Focusable, PanelSection, PanelSectionRow, showModal } from "@decky/ui";
import { FaCloud, FaGamepad, FaSync, FaTrash } from "react-icons/fa";
import { CloudStorageInfo } from "../api";
import { formatAge, formatBytes, useI18n } from "../i18n";

interface Props {
  connected: boolean;
  busy: boolean;
  cloud: CloudStorageInfo | null;
  covers: Record<string, string>;
  onRefresh: () => void;
  onDeleteCloudGame: (gameId: string) => void;
}

export const CloudTab: React.FC<Props> = ({
  connected,
  busy,
  cloud,
  covers,
  onRefresh,
  onDeleteCloudGame,
}) => {
  const { isEs, T } = useI18n();

  if (!connected) {
    return (
      <PanelSection title={T.cloudSectionTitle}>
        <PanelSectionRow>
          <div className="ss-card" style={{ padding: "14px 10px", textAlign: "center", fontSize: "11.5px", color: "#94a3b8" }}>
            {T.cloudConnectHint}
          </div>
        </PanelSectionRow>
      </PanelSection>
    );
  }

  const total = cloud?.total_bytes ?? 0;
  const used = cloud?.used_bytes ?? 0;
  const free = cloud?.free_bytes ?? 0;
  const ssBytes = cloud?.savesync_used_bytes ?? 0;
  const usedPct = total > 0 ? Math.min(100, (used / total) * 100) : 0;
  const ssPct = total > 0 ? Math.min(usedPct, (ssBytes / total) * 100) : 0;

  return (
    <PanelSection title={T.cloudSectionTitle}>
      <PanelSectionRow>
        <Focusable
          role="button"
          tabIndex={busy ? -1 : 0}
          noFocusRing
          className="ss-btn ss-btn-accent"
          focusClassName="ss-focus"
          aria-disabled={busy}
          onClick={() => {
            if (!busy) onRefresh();
          }}
          onOKButton={(e) => {
            e.stopPropagation();
            if (!busy) onRefresh();
          }}
        >
          <FaSync size={10} className={busy ? "ss-spin" : undefined} />
          <span>{T.refreshBtn}</span>
        </Focusable>
      </PanelSectionRow>

      {cloud && (
        <PanelSectionRow>
          <div className="ss-card">
            <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", fontSize: "11px", fontWeight: 700, color: "#f8fafc" }}>
              <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
                <FaCloud size={11} color="#38bdf8" />
                <span>{T.cloudSaveSyncUsed}</span>
              </span>
              <span style={{ color: "#7dd3fc" }}>{formatBytes(ssBytes)}</span>
            </div>

            {total > 0 && (
              <>
                <div className="ss-track">
                  <div className="ss-fill" style={{ width: `${Math.max(2, usedPct)}%`, background: "rgba(148, 163, 184, 0.45)" }} />
                  <div className="ss-fill" style={{ width: `${ssBytes > 0 ? Math.max(2, ssPct) : 0}%`, background: "#38bdf8" }} />
                </div>
                <div style={{ display: "flex", justifyContent: "space-between", fontSize: "10px", color: "#94a3b8" }}>
                  <span>
                    {T.cloudUsedLabel}: {formatBytes(used)}
                  </span>
                  <span>
                    {T.cloudFreeLabel}: {formatBytes(free)} / {formatBytes(total)}
                  </span>
                </div>
                <div style={{ display: "flex", gap: "10px", fontSize: "9.5px", color: "#94a3b8" }}>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: "4px" }}>
                    <span style={{ width: 7, height: 7, borderRadius: 99, background: "#38bdf8" }} />
                    <span>SaveSync</span>
                  </span>
                  <span style={{ display: "inline-flex", alignItems: "center", gap: "4px" }}>
                    <span style={{ width: 7, height: 7, borderRadius: 99, background: "rgba(148,163,184,0.55)" }} />
                    <span>{T.cloudOtherUsed}</span>
                  </span>
                </div>
              </>
            )}
          </div>
        </PanelSectionRow>
      )}

      {cloud && cloud.games.length === 0 ? (
        <PanelSectionRow>
          <div className="ss-card" style={{ textAlign: "center", padding: "14px 10px", color: "#94a3b8", fontSize: "11.5px" }}>
            {T.cloudNoGames}
          </div>
        </PanelSectionRow>
      ) : cloud ? (
        <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
          {cloud.games.map((g) => {
            const coverSrc = covers[g.game_id];
            return (
              <div key={g.game_id} className="ss-card" style={{ padding: "8px 9px" }}>
                <div style={{ display: "flex", alignItems: "center", gap: "8px" }}>
                  <div
                    style={{
                      width: "32px",
                      height: "44px",
                      borderRadius: "5px",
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
                      <img src={coverSrc} alt="" style={{ width: "100%", height: "100%", objectFit: "cover", display: "block" }} />
                    ) : (
                      <FaGamepad size={12} color="#64748b" />
                    )}
                  </div>
                  <div style={{ flex: 1, minWidth: 0, display: "flex", flexDirection: "column", gap: "3px" }}>
                    <div style={{ display: "flex", alignItems: "center", justifyContent: "space-between", gap: "6px" }}>
                      <span style={{ fontSize: "11.5px", fontWeight: 700, color: "#f8fafc", overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                        {g.name}
                      </span>
                      <span style={{ fontSize: "10.5px", fontWeight: 700, color: "#7dd3fc", flexShrink: 0 }}>
                        {formatBytes(g.compressed_bytes)}
                      </span>
                    </div>
                    <div style={{ fontSize: "10px", color: "#94a3b8" }}>
                      {formatBytes(g.total_bytes)} · {g.device_name} · {formatAge(g.latest_mtime_ms, isEs)}
                    </div>
                  </div>
                </div>
                <Focusable
                  role="button"
                  tabIndex={busy ? -1 : 0}
                  noFocusRing
                  className="ss-btn ss-btn-danger"
                  focusClassName="ss-focus"
                  aria-disabled={busy}
                  style={{ minHeight: "26px", padding: "4px 8px", fontSize: "10.5px" }}
                  onClick={() => {
                    if (busy) return;
                    showModal(
                      <ConfirmModal
                        strTitle={T.confirmDeleteCloudTitle}
                        strDescription={`${g.name}\n${T.confirmDeleteCloudDesc}`}
                        onOK={() => onDeleteCloudGame(g.game_id)}
                      />
                    );
                  }}
                  onOKButton={(e) => {
                    e.stopPropagation();
                    if (busy) return;
                    showModal(
                      <ConfirmModal
                        strTitle={T.confirmDeleteCloudTitle}
                        strDescription={`${g.name}\n${T.confirmDeleteCloudDesc}`}
                        onOK={() => onDeleteCloudGame(g.game_id)}
                      />
                    );
                  }}
                >
                  <FaTrash size={9} />
                  <span>{T.deleteCloudBtn}</span>
                </Focusable>
              </div>
            );
          })}
        </div>
      ) : null}
    </PanelSection>
  );
};
