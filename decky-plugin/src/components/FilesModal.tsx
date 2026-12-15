import React, { useEffect, useState } from "react";
import { DialogBody, DialogButton, DialogButtonPrimary, DialogFooter, DialogHeader, Focusable, ModalRoot } from "@decky/ui";
import { GameRecord, syncFiles } from "../api";
import { useI18n } from "../i18n";

interface Props {
  game: GameRecord;
  onSaved: () => void;
  closeModal?: () => void;
}

export const FilesModal: React.FC<Props> = ({ game, onSaved, closeModal }) => {
  const { isEs, T } = useI18n();
  const [files, setFiles] = useState<string[]>([]);
  const [selected, setSelected] = useState(new Set<string>());
  const [all, setAll] = useState(true);
  const [busy, setBusy] = useState(true);
  const [ready, setReady] = useState(false);
  const [error, setError] = useState("");

  useEffect(() => {
    syncFiles(game.game_id, game.save_path!, false, null).then(result => {
      if (result.error || !result.files) throw Error(result.error);
      setFiles(Array.from(new Set([...result.files, ...(result.selected ?? [])])).sort());
      setSelected(new Set(result.selected ?? result.files));
      setAll(result.selected == null);
      setReady(true);
    }).catch(e => setError(String(e))).finally(() => setBusy(false));
  }, [game.game_id, game.save_path]);

  const save = async () => {
    setBusy(true);
    try {
      const result = await syncFiles(game.game_id, game.save_path!, true, all ? null : Array.from(selected));
      if (result.error) throw Error(result.error);
      closeModal?.();
      onSaved();
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  return (
    <ModalRoot closeModal={closeModal} onCancel={() => closeModal?.()}>
      <DialogHeader>{isEs ? "Archivos a sincronizar" : "Files to sync"}</DialogHeader>
      <DialogBody>
        <Focusable style={{ display: "flex", flexDirection: "column", gap: 6 }}>
          <DialogButton disabled={busy || !ready} onClick={() => setAll(!all)}>
            {all ? "☑ " : "☐ "}{isEs ? "Carpeta completa, incluidos archivos nuevos" : "Entire folder, including new files"}
          </DialogButton>
          {!all && <>
            <div style={{fontSize: 14}}>{isEs ? "Solo se sincronizan los marcados. Marcá también las ranuras nuevas." : "Only checked files sync. Select new slots too."}</div>
            <DialogButton disabled={busy} onClick={() => setSelected(selected.size ? new Set() : new Set(files))}>
              {selected.size ? (isEs ? "Desmarcar todos" : "Clear all") : (isEs ? "Marcar todos" : "Select all")} ({selected.size}/{files.length})
            </DialogButton>
            <Focusable style={{maxHeight: "32vh", overflowY: "auto"}}>
              {files.map(name => <DialogButton key={name} disabled={busy}
                style={{textAlign: "left", whiteSpace: "normal", overflowWrap: "anywhere", fontSize: 14}}
                onClick={() => {
                  const next = new Set(selected);
                  if (next.has(name)) next.delete(name); else next.add(name);
                  setSelected(next);
                }}>{selected.has(name) ? "☑ " : "☐ "}{name}</DialogButton>)}
            </Focusable>
          </>}
          {error && <div style={{color: "#fca5a5"}}>{error}</div>}
        </Focusable>
      </DialogBody>
      <DialogFooter>
        <Focusable flow-children="row" style={{display: "flex", gap: 8}}>
          <DialogButtonPrimary disabled={!ready || busy || (!all && !selected.size)} onClick={() => void save()}>
            {isEs ? "Guardar" : "Save"}
          </DialogButtonPrimary>
          <DialogButton onClick={() => closeModal?.()}>{T.cancelBtn}</DialogButton>
        </Focusable>
      </DialogFooter>
    </ModalRoot>
  );
};
