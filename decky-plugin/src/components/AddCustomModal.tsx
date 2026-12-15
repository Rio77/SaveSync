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
  TextField,
} from "@decky/ui";
import { FaFolderOpen } from "react-icons/fa";
import { T } from "../i18n";

interface Props {
  onSave: (name: string, savePath: string, cloudId: string) => Promise<void>;
  closeModal?: () => void;
}

export const AddCustomModal: React.FC<Props> = ({ onSave, closeModal }) => {
  const [name, setName] = useState("");
  const [cloudId, setCloudId] = useState("");
  const [savePath, setSavePath] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");

  const pickFolder = async () => {
    try {
      const res = await openFilePicker(
        FileSelectionType.FOLDER,
        savePath || "/home/deck",
        false,
        true
      );
      if (res?.realpath || res?.path) {
        setSavePath(res.realpath || res.path);
      }
    } catch {
      // cancelled
    }
  };

  const submit = async () => {
    if (!name.trim()) return;
    setSaving(true);
    setError("");
    try {
      await onSave(name.trim(), savePath.trim(), cloudId.trim());
      closeModal?.();
    } catch (e) {
      setError(String(e));
      setSaving(false);
    }
  };

  return (
    <ModalRoot closeModal={closeModal} onCancel={() => { if (!saving) closeModal?.(); }}>
      <DialogHeader>{T.addCustomTitle}</DialogHeader>
      <DialogBody>
        <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
          <div style={{ fontSize: "11.5px", color: "#cbd5e1", lineHeight: 1.4 }}>{T.addCustomDesc}</div>
          <TextField
            label={T.customNameLabel}
            value={name}
            focusOnMount
            disabled={saving}
            onChange={(e) => setName(e.target.value)}
          />
          <TextField
            label={T.customIdLabel}
            value={cloudId}
            placeholder="custom_game"
            disabled={saving}
            onChange={(e) => setCloudId(e.target.value)}
          />
          <DialogButton disabled={saving} onClick={() => void pickFolder()}>
            <span style={{ display: "inline-flex", alignItems: "center", gap: "6px" }}>
              <FaFolderOpen size={12} />
              <span>{T.customFolderBtn}</span>
            </span>
          </DialogButton>
          {savePath ? (
            <div style={{ fontSize: "11px", color: "#7dd3fc", wordBreak: "break-all" }}>{savePath}</div>
          ) : (
            <div style={{ fontSize: "11px", color: "#94a3b8", lineHeight: 1.35 }}>{T.customFolderOptionalHint}</div>
          )}
          {error ? <div style={{ fontSize: "11.5px", color: "#fca5a5" }}>{error}</div> : null}
        </div>
      </DialogBody>
      <DialogFooter>
        <Focusable flow-children="row" style={{ display: "flex", gap: "8px", justifyContent: "flex-end", width: "100%" }}>
          <DialogButton disabled={saving} onClick={() => closeModal?.()}>
            {T.cancelBtn}
          </DialogButton>
          <DialogButtonPrimary disabled={saving || !name.trim()} onClick={() => void submit()}>
            {T.customSaveBtn}
          </DialogButtonPrimary>
        </Focusable>
      </DialogFooter>
    </ModalRoot>
  );
};
