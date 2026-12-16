import React, { useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { AlertCircle, CheckCircle2, Loader2 } from "lucide-react";
import { VoiceHudPayload } from "../types";

export const VoiceHud: React.FC = () => {
  const [hud, setHud] = useState<VoiceHudPayload>({
    phase: "idle",
    text: "",
    elapsedS: 0,
  });

  useEffect(() => {
    const unlisten = listen<VoiceHudPayload>("voice-hud-state", (event) => {
      setHud(event.payload);
    });
    return () => {
      void unlisten.then((u) => u());
    };
  }, []);

  if (hud.phase === "idle") {
    return <div className="voice-hud-wrap" />;
  }

  return (
    <div className="voice-hud-wrap">
      <div className="voice-hud-pill">
        {hud.phase === "listening" && <span className="hud-dot-rec" />}
        {hud.phase === "shortcut" && (
          <span
            className="hud-dot-rec"
            style={{ background: "#0a84ff", boxShadow: "0 0 0 3px rgba(10, 132, 255, 0.25)" }}
          />
        )}
        {hud.phase === "layer" && (
          <span
            className="hud-dot-rec"
            style={{
              background: hud.elapsedS >= 2 ? "#bf5af2" : "#30d158",
              boxShadow:
                hud.elapsedS >= 2
                  ? "0 0 0 3px rgba(191, 90, 242, 0.25)"
                  : "0 0 0 3px rgba(48, 209, 88, 0.25)",
            }}
          />
        )}
        {hud.phase === "transcribing" && (
          <Loader2 size={16} color="#0a84ff" className="animate-spin" />
        )}
        {hud.phase === "inserted" && <CheckCircle2 size={16} color="#30d158" />}
        {hud.phase === "error" && <AlertCircle size={16} color="#ff453a" />}

        <span
          style={{
            overflow: "hidden",
            textOverflow: "ellipsis",
            whiteSpace: "nowrap",
            maxWidth: hud.phase === "shortcut" ? 300 : 230,
          }}
        >
          {hud.text}
        </span>

        {hud.phase === "listening" && (
          <span style={{ color: "#98989f", fontVariantNumeric: "tabular-nums", fontSize: 12 }}>
            {hud.elapsedS.toFixed(1)}s
          </span>
        )}
      </div>
    </div>
  );
};
