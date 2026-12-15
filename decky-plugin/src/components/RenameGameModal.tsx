import React, { useState } from "react";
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
import { T } from "../i18n";

interface Props {
  initialName: string;
  hasCustomName: boolean;
  onSave: (newName: string, refreshCover: boolean) => Promise<void>;
  closeModal?: () => void;
}

export const RenameGameModal: React.FC<Props> = ({
  initialName,
  hasCustomName,
  onSave,
  closeModal,
}) => {
  const [name, setName] = useState(initialName);
  const [saving, setSaving] = useState(false);

  const submit = async (value: string, fetchCover: boolean) => {
    setSaving(true);
    try {
      await onSave(value, fetchCover);
      closeModal?.();
    } finally {
      setSaving(false);
    }
  };

  return (
    <ModalRoot closeModal={closeModal} onCancel={() => { if (!saving) closeModal?.(); }}>
      <DialogHeader>{T.renameModalTitle}</DialogHeader>
      <DialogBody>
        <div style={{ display: "flex", flexDirection: "column", gap: "10px" }}>
          <div style={{ fontSize: "11.5px", color: "#cbd5e1", lineHeight: 1.4 }}>{T.renameModalHint}</div>
          <TextField
            label={T.customNameLabel}
            value={name}
            focusOnMount
            disabled={saving}
            onChange={(e) => setName(e.target.value)}
          />
        </div>
      </DialogBody>
      <DialogFooter>
        <Focusable flow-children="row" style={{ display: "flex", gap: "6px", justifyContent: "flex-end", flexWrap: "wrap", width: "100%" }}>
          {hasCustomName && (
            <DialogButton disabled={saving} onClick={() => void submit("", false)}>
              {T.renameResetBtn}
            </DialogButton>
          )}
          <DialogButton disabled={saving} onClick={() => closeModal?.()}>
            {T.cancelBtn}
          </DialogButton>
          <DialogButton disabled={saving || !name.trim()} onClick={() => void submit(name.trim(), false)}>
            {T.renameSaveOnlyBtn}
          </DialogButton>
          <DialogButtonPrimary disabled={saving || !name.trim()} onClick={() => void submit(name.trim(), true)}>
            {T.renameSaveAndCoverBtn}
          </DialogButtonPrimary>
        </Focusable>
      </DialogFooter>
    </ModalRoot>
  );
};
