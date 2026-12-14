import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { ArrowLeft, X } from "lucide-react";
import { WheelViewState } from "../types";
import { WheelIcon } from "../components/IconMapper";

export const WheelOverlay: React.FC = () => {
  const [state, setState] = useState<WheelViewState | null>(null);
  const [hovered, setHovered] = useState<number | null>(null);

  useEffect(() => {
    const unlisten = listen<WheelViewState>("wheel-state", (event) => {
      setState(event.payload);
      setHovered(null);
    });

    const onKeyDown = (e: KeyboardEvent) => {
      if (e.repeat) return;
      if (e.key === "Escape") {
        e.preventDefault();
        void invoke("close_wheel_now");
      } else if (e.key === "Backspace") {
        e.preventDefault();
        void invoke("wheel_go_back");
      }
    };
    window.addEventListener("keydown", onKeyDown);

    return () => {
      void unlisten.then((u) => u());
      window.removeEventListener("keydown", onKeyDown);
    };
  }, []);

  if (!state || !state.open) {
    return <div className="wheel-root" />;
  }

  const items = state.items;
  const compact = items.length > 7 || items.some((i) => i.iconTheme === "emoji");
  const radius = items.length >= 9 ? 226 : compact ? 198 : 206;
  const cx = 340;
  const cy = 340;

  const handleBack = (e?: React.MouseEvent) => {
    if (e) {
      e.preventDefault();
      e.stopPropagation();
    }
    void invoke("wheel_go_back");
  };

  return (
    <div
      className="wheel-root"
      onContextMenu={handleBack}
      onClick={(e) => {
        if (e.target === e.currentTarget) {
          void invoke("close_wheel_now");
        }
      }}
    >
      <div className="wheel-stage" onContextMenu={handleBack}>
        <svg
          width="680"
          height="680"
          viewBox="0 0 680 680"
          style={{ position: "absolute", inset: 0, pointerEvents: "none" }}
        >
          <circle
            cx={cx}
            cy={cy}
            r={radius}
            fill="none"
            stroke="rgba(255,255,255,0.08)"
            strokeWidth="1.5"
            strokeDasharray="4 6"
          />
          {items.map((item) => {
            const rad = ((item.angle - 90) * Math.PI) / 180;
            const nx = cx + radius * Math.cos(rad);
            const ny = cy + radius * Math.sin(rad);
            const isActive =
              hovered === item.index ||
              (hovered === null && state.selectedIndex === item.index);
            return (
              <line
                key={item.index}
                x1={cx}
                y1={cy}
                x2={nx}
                y2={ny}
                stroke={
                  isActive ? "rgba(10, 132, 255, 0.78)" : "rgba(255, 255, 255, 0.1)"
                }
                strokeWidth={isActive ? 2.5 : 1.2}
              />
            );
          })}
        </svg>

        <button
          type="button"
          className="wheel-hub"
          onClick={handleBack}
          title={state.depth > 0 ? "Go back (LT / Right-Click)" : "Close (B / Right-Click)"}
        >
          {state.depth > 0 ? <ArrowLeft size={20} /> : <X size={20} />}
          <span style={{ fontSize: 12.5, fontWeight: 700, marginTop: 4, lineHeight: 1.15, color: "#ffffff" }}>
            {state.currentTitle}
          </span>
          <span style={{ fontSize: 10.5, color: "#c7c7d1", marginTop: 3 }}>
            {state.depth > 0 ? "LT / X · Back" : "B · Close"}
          </span>
        </button>

        {items.map((item) => {
          const rad = ((item.angle - 90) * Math.PI) / 180;
          const x = cx + radius * Math.cos(rad);
          const y = cy + radius * Math.sin(rad);
          const isSubmenu = item.nodeType === "submenu";
          const isSelected =
            hovered === item.index ||
            (hovered === null && state.selectedIndex === item.index);
          return (
            <button
              key={`${state.depth}-${item.index}-${item.name}`}
              type="button"
              className={`wheel-node ${compact ? "compact" : ""} ${
                isSubmenu ? "submenu-badge" : ""
              } ${isSelected ? "hovered" : ""}`}
              style={{ left: `${x}px`, top: `${y}px` }}
              onMouseEnter={() => setHovered(item.index)}
              onMouseLeave={() => setHovered(null)}
              onClick={(e) => {
                e.stopPropagation();
                void invoke("wheel_activate_node", { index: item.index });
              }}
            >
              <WheelIcon
                icon={item.icon}
                iconTheme={item.iconTheme}
                size={compact ? 18 : 20}
              />
              {!compact && (
                <span
                  style={{
                    fontSize: 12,
                    fontWeight: 600,
                    lineHeight: 1.2,
                    color: "#ffffff",
                    textShadow: "0 1px 2px rgba(0,0,0,0.85)",
                    textAlign: "center",
                    maxWidth: "98px",
                    overflow: "hidden",
                    textOverflow: "ellipsis",
                    display: "-webkit-box",
                    WebkitLineClamp: 2,
                    WebkitBoxOrient: "vertical",
                  }}
                >
                  {item.name}
                </span>
              )}
              {compact && item.iconTheme !== "emoji" && (
                <span
                  style={{
                    fontSize: 11,
                    fontWeight: 600,
                    color: "#ffffff",
                    textShadow: "0 1px 2px rgba(0,0,0,0.85)",
                  }}
                >
                  {item.name.slice(0, 12)}
                </span>
              )}
              {isSubmenu && (
                <span
                  style={{
                    fontSize: 9,
                    color: hovered === item.index ? "#fff" : "#5cb3ff",
                    fontWeight: 600,
                  }}
                >
                  Submenu
                </span>
              )}
            </button>
          );
        })}
      </div>
    </div>
  );
};
