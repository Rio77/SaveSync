import React, { useEffect, useRef } from "react";
import { DialogBody, DialogHeader, Focusable, ModalRoot } from "@decky/ui";
import { SaveSyncStyles } from "./ui";

export interface ActionMenuItem {
  id: string;
  label: string;
  icon: React.ReactNode;
  tone?: "default" | "destructive";
  disabled?: boolean;
  separatorBefore?: boolean;
  onSelect: () => void;
}

interface Props {
  title: string;
  subtitle?: string;
  items: ActionMenuItem[];
  closeModal?: () => void;
}

export const ActionMenuModal: React.FC<Props> = ({ title, subtitle, items, closeModal }) => {
  const firstRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    const t = window.setTimeout(() => firstRef.current?.focus(), 30);
    return () => window.clearTimeout(t);
  }, []);

  let assigned = false;

  const pick = (item: ActionMenuItem) => {
    if (item.disabled) return;
    closeModal?.();
    window.setTimeout(() => item.onSelect(), 0);
  };

  return (
    <ModalRoot bHideCloseIcon closeModal={closeModal} onCancel={() => closeModal?.()}>
      <SaveSyncStyles />
      <DialogHeader>
        <div style={{ display: "flex", flexDirection: "column", gap: "2px", minWidth: 0, width: "100%" }}>
          <span
            style={{
              fontSize: "15px",
              fontWeight: 700,
              color: "#f8fafc",
              overflow: "hidden",
              textOverflow: "ellipsis",
              whiteSpace: "nowrap",
            }}
          >
            {title}
          </span>
          {subtitle ? (
            <span
              style={{
                direction: "rtl",
                textAlign: "left",
                fontSize: "11px",
                color: "#94a3b8",
                overflow: "hidden",
                textOverflow: "ellipsis",
                whiteSpace: "nowrap",
              }}
            >
              <bdi dir="ltr">{subtitle}</bdi>
            </span>
          ) : null}
        </div>
      </DialogHeader>
      <DialogBody>
        <Focusable style={{ display: "flex", flexDirection: "column", gap: "5px" }}>
          {items.map((item) => {
            const isFirst = !item.disabled && !assigned;
            if (isFirst) assigned = true;
            return (
              <React.Fragment key={item.id}>
                {item.separatorBefore && (
                  <div style={{ height: "1px", background: "rgba(255,255,255,0.1)", margin: "2px 0" }} />
                )}
                <Focusable
                  ref={isFirst ? firstRef : undefined}
                  role="button"
                  tabIndex={item.disabled ? -1 : 0}
                  noFocusRing
                  className={item.tone === "destructive" ? "ss-btn ss-btn-danger" : "ss-btn"}
                  focusClassName="ss-focus"
                  aria-disabled={Boolean(item.disabled)}
                  style={{
                    justifyContent: "flex-start",
                    padding: "8px 11px",
                    fontSize: "12px",
                  }}
                  onClick={() => pick(item)}
                  onOKButton={(e) => {
                    e.stopPropagation();
                    pick(item);
                  }}
                >
                  <span style={{ display: "inline-flex", flexShrink: 0 }}>{item.icon}</span>
                  <span style={{ overflow: "hidden", textOverflow: "ellipsis", whiteSpace: "nowrap" }}>
                    {item.label}
                  </span>
                </Focusable>
              </React.Fragment>
            );
          })}
        </Focusable>
      </DialogBody>
    </ModalRoot>
  );
};
