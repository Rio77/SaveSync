import React from "react";

export const SaveSyncStyles: React.FC = () => (
  <style>{`
    @keyframes ss-spin {
      from { transform: rotate(0deg); }
      to { transform: rotate(360deg); }
    }
    .ss-spin {
      animation: ss-spin 0.9s linear infinite;
    }
    .ss-card {
      width: 100%;
      box-sizing: border-box;
      padding: 10px 11px;
      border-radius: 10px;
      background: rgba(19, 26, 38, 0.85);
      border: 1px solid rgba(255, 255, 255, 0.08);
      display: flex;
      flex-direction: column;
      gap: 6px;
      transition: border-color 120ms ease, background 120ms ease;
    }
    .ss-card-btn {
      width: 100%;
      box-sizing: border-box;
      padding: 8px 9px;
      border-radius: 10px;
      background: rgba(19, 26, 38, 0.85);
      border: 1px solid rgba(255, 255, 255, 0.08);
      display: flex;
      align-items: center;
      gap: 9px;
      cursor: pointer;
      outline: none !important;
      transition: border-color 110ms ease, background 110ms ease, box-shadow 110ms ease;
    }
    .ss-card-btn.ss-running {
      background: rgba(16, 34, 42, 0.9);
      border-color: rgba(74, 222, 128, 0.35);
    }
    .ss-card-btn:is(:hover, :focus, .ss-focus) {
      background: rgba(30, 44, 66, 0.96);
      border-color: rgba(125, 211, 252, 0.85);
      box-shadow: 0 0 0 2px rgba(56, 189, 248, 0.38);
    }
    .ss-seg {
      display: grid;
      gap: 3px;
      padding: 3px;
      border-radius: 9px;
      background: rgba(15, 23, 42, 0.72);
      border: 1px solid rgba(255, 255, 255, 0.07);
      width: 100%;
      box-sizing: border-box;
    }
    .ss-btn {
      box-sizing: border-box;
      min-width: 0;
      padding: 6px 8px;
      border-radius: 7px;
      background: rgba(255, 255, 255, 0.05) !important;
      border: 1px solid rgba(255, 255, 255, 0.08) !important;
      color: #e2e8f0 !important;
      font-size: 11px;
      font-weight: 600;
      cursor: pointer;
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 5px;
      outline: none !important;
      transition: background 110ms ease, border-color 110ms ease, color 110ms ease;
    }
    .ss-btn[aria-pressed="true"],
    .ss-btn.ss-btn-accent {
      background: rgba(56, 189, 248, 0.22) !important;
      border-color: rgba(56, 189, 248, 0.75) !important;
      color: #ffffff !important;
    }
    .ss-btn.ss-btn-ok {
      background: rgba(34, 197, 94, 0.22) !important;
      border-color: rgba(74, 222, 128, 0.55) !important;
      color: #dcfce7 !important;
    }
    .ss-btn.ss-btn-danger {
      background: rgba(220, 38, 38, 0.2) !important;
      border-color: rgba(248, 113, 113, 0.45) !important;
      color: #fecaca !important;
    }
    .ss-btn:disabled,
    .ss-btn[aria-disabled="true"] {
      opacity: 0.42;
      cursor: default;
    }
    .ss-btn:not([aria-disabled="true"]):is(:hover, :focus, .ss-focus) {
      background: #e0f2fe !important;
      border-color: #ffffff !important;
      color: #0b1626 !important;
      box-shadow: 0 0 0 2px rgba(56, 189, 248, 0.45);
    }
    .ss-track {
      position: relative;
      width: 100%;
      height: 7px;
      border-radius: 999px;
      background: rgba(255, 255, 255, 0.1);
      overflow: hidden;
    }
    .ss-fill {
      position: absolute;
      top: 0;
      left: 0;
      height: 100%;
      border-radius: 999px;
      transition: width 180ms ease;
    }
  `}</style>
);

export const KeyBadge: React.FC<{ label: string }> = ({ label }) => (
  <span
    style={{
      display: "inline-flex",
      alignItems: "center",
      padding: "1px 5px",
      borderRadius: "4px",
      background: "rgba(15, 23, 42, 0.78)",
      border: "1px solid rgba(255, 255, 255, 0.16)",
      color: "#cbd5e1",
      fontSize: "9px",
      fontWeight: 700,
    }}
  >
    {label}
  </span>
);
