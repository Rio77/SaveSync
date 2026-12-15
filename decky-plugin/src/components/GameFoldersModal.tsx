import React, { useState } from "react";
import { FileSelectionType, openFilePicker } from "@decky/api";
import {
  DialogBody,
  DialogButton,
  DialogButtonPrimary,
  DialogFooter,
  DialogHeader,
  Focusable,
  ModalRoot,
} from "@decky/ui";
import { FaFolderOpen, FaTrash } from "react-icons/fa";
import { T } from "../i18n";

interface Props {
  initialRoots: string[];
  onAdd: (dir: string) => Promise<void>;
  onRemove: (dir: string) => Promise<void>;
  closeModal?: () => void;
}

export const GameFoldersModal: React.FC<Props> = ({
  initialRoots,
  onAdd,
  onRemove,
  closeModal,
}) => {
  const [roots, setRoots] = useState<string[]>(initialRoots);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");

  const pickFolder = async () => {
    try {
      const res = await openFilePicker(
        FileSelectionType.FOLDER,
        roots[0] || "/home/deck",
        false,
        true
      );
      const chosen = res?.realpath || res?.path;
      if (!chosen) return;
      setBusy(true);
      setError("");
      try {
        await onAdd(chosen);
        setRoots((prev) => (prev.includes(chosen) ? prev : [...prev, chosen]));
      } catch (e) {
        setError(String(e));
      } finally {
        setBusy(false);
      }
    } catch {
      // cancelled
    }
  };

  const remove = async (dir: string) => {
    setBusy(true);
    setError("");
    try {
      await onRemove(dir);
      setRoots((prev) => prev.filter((r) => r !== dir));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  return (
    <ModalRoot closeModal={closeModal} onCancel={() => { if (!busy) closeModal?.(); }}>
      <DialogHeader>{T.gameFoldersTitle}</DialogHeader>
      <DialogBody>
        <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
          <div style={{ fontSize: "12px", color: "#cbd5e1", lineHeight: 1.4 }}>{T.gameFoldersHint}</div>
          {roots.length === 0 ? (
            <div style={{ fontSize: "12px", color: "#94a3b8", padding: "8px 0" }}>{T.noGameFolders}</div>
          ) : (
            <div style={{ display: "flex", flexDirection: "column", gap: "6px" }}>
              {roots.map((dir) => (
                <Focusable
                  key={dir}
                  flow-children="row"
                  style={{
                    display: "grid",
                    gridTemplateColumns: "1fr auto",
                    alignItems: "center",
                    gap: "8px",
                    padding: "6px 8px",
                    borderRadius: "6px",
                    background: "rgba(30,41,59,0.7)",
                  }}
                >
                  <span style={{ fontSize: "11.5px", color: "#e2e8f0", wordBreak: "break-all" }}>{dir}</span>
                  <DialogButton
                    disabled={busy}
                    aria-label={T.removeFolderBtn}
                    style={{ minWidth: "36px", width: "36px", padding: "6px 0" }}
                    onClick={() => void remove(dir)}
                  >
                    <FaTrash size={11} color="#fca5a5" />
                  </DialogButton>
                </Focusable>
              ))}
            </div>
          )}
          {error ? <div style={{ fontSize: "11.5px", color: "#fca5a5" }}>{error}</div> : null}
        </div>
      </DialogBody>
      <DialogFooter>
        <Focusable flow-children="row" style={{ display: "flex", gap: "8px", justifyContent: "flex-end", width: "100%" }}>
          <DialogButtonPrimary disabled={busy} onClick={() => void pickFolder()}>
            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
              <FaFolderOpen size={12} />
              <span>{T.addGameFolderBtn}</span>
            </span>
          </DialogButtonPrimary>
          <DialogButton disabled={busy} onClick={() => closeModal?.()}>
            {T.cancelBtn}
          </DialogButton>
        </Focusable>
      </DialogFooter>
    </ModalRoot>
  );
};
