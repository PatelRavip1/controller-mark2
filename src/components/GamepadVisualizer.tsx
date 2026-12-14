import React from "react";
import { ControllerProfile, GamepadTelemetry } from "../types";

interface Props {
  telemetry: GamepadTelemetry;
  profile: ControllerProfile;
}

const MASK = {
  DPAD_UP: 0x0001,
  DPAD_DOWN: 0x0002,
  DPAD_LEFT: 0x0004,
  DPAD_RIGHT: 0x0008,
  START: 0x0010,
  BACK: 0x0020,
  L3: 0x0040,
  R3: 0x0080,
  LB: 0x0100,
  RB: 0x0200,
  GUIDE: 0x0400,
  A: 0x1000,
  B: 0x2000,
  X: 0x4000,
  Y: 0x8000,
};

export const GamepadVisualizer: React.FC<Props> = ({ telemetry, profile }) => {
  const b = telemetry.buttons;
  const isOn = (mask: number) => (b & mask) !== 0;

  const lxNorm = Math.max(-1, Math.min(1, telemetry.lx / 32767));
  const lyNorm = Math.max(-1, Math.min(1, telemetry.ly / 32767));
  const rxNorm = Math.max(-1, Math.min(1, telemetry.rx / 32767));
  const ryNorm = Math.max(-1, Math.min(1, telemetry.ry / 32767));

  const ltFrac = Math.max(0, Math.min(1, telemetry.lt / 255));
  const rtFrac = Math.max(0, Math.min(1, telemetry.rt / 255));
  const ltPct = Math.round(ltFrac * 100);
  const rtPct = Math.round(rtFrac * 100);

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10 }}>
      {/* Analog Trigger Bars */}
      <div style={{ display: "flex", gap: 14, alignItems: "center" }}>
        <div style={{ flex: 1 }}>
          <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11, color: "#a1a1aa", marginBottom: 4 }}>
            <span>LT · {profile.lt.label}</span>
            <span style={{ fontVariantNumeric: "tabular-nums" }}>{ltPct}%</span>
          </div>
          <div style={{ height: 6, borderRadius: 99, background: "rgba(180,190,254,0.1)", overflow: "hidden" }}>
            <div style={{ width: `${ltPct}%`, height: "100%", background: ltPct > 8 ? "#89b4fa" : "transparent", transition: "width 35ms" }} />
          </div>
        </div>
        <div style={{ flex: 1 }}>
          <div style={{ display: "flex", justifyContent: "space-between", fontSize: 11, color: "#a6adc8", marginBottom: 4 }}>
            <span>RT · {profile.rt.label}</span>
            <span style={{ fontVariantNumeric: "tabular-nums" }}>{rtPct}%</span>
          </div>
          <div style={{ height: 6, borderRadius: 99, background: "rgba(180,190,254,0.1)", overflow: "hidden" }}>
            <div style={{ width: `${rtPct}%`, height: "100%", background: rtPct > 8 ? "#a6e3a1" : "transparent", transition: "width 35ms" }} />
          </div>
        </div>
      </div>

      {/* Sculpted Xbox / EasySMX X20 SVG */}
      <svg viewBox="0 0 480 300" style={{ width: "100%", maxHeight: 270, filter: "drop-shadow(0 14px 24px rgba(0,0,0,0.5))" }}>
        <defs>
          <linearGradient id="cm2Body" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#313244" />
            <stop offset="50%" stopColor="#1e1e2e" />
            <stop offset="100%" stopColor="#181825" />
          </linearGradient>
          <linearGradient id="cm2Grip" x1="0" y1="0" x2="1" y2="1">
            <stop offset="0%" stopColor="#242537" />
            <stop offset="100%" stopColor="#11111b" />
          </linearGradient>
          <radialGradient id="cm2Well" cx="50%" cy="45%" r="55%">
            <stop offset="0%" stopColor="#11111b" />
            <stop offset="80%" stopColor="#181825" />
            <stop offset="100%" stopColor="#313244" />
          </radialGradient>
          <radialGradient id="cm2Cap" cx="42%" cy="35%" r="60%">
            <stop offset="0%" stopColor="#45475a" />
            <stop offset="65%" stopColor="#313244" />
            <stop offset="100%" stopColor="#181825" />
          </radialGradient>
          <linearGradient id="cm2Bumper" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="#45475a" />
            <stop offset="100%" stopColor="#313244" />
          </linearGradient>
        </defs>

        {/* Analog Triggers (LT / RT) peeking behind shoulders */}
        <path
          d="M 102 44 C 106 20, 128 14, 148 16 L 154 38 L 98 48 Z"
          fill={ltPct > 10 ? "#89b4fa" : "#181825"}
          stroke="rgba(180,190,254,0.2)"
          strokeWidth="1.2"
        />
        <path
          d="M 378 44 C 374 20, 352 14, 332 16 L 326 38 L 382 48 Z"
          fill={rtPct > 10 ? "#a6e3a1" : "#181825"}
          stroke="rgba(180,190,254,0.2)"
          strokeWidth="1.2"
        />

        {/* Curved Bumpers (LB / RB) */}
        <path
          d="M 76 62 C 84 40, 118 32, 162 34 L 166 49 C 126 48, 96 54, 80 70 Z"
          fill={isOn(MASK.LB) ? "#f38ba8" : "url(#cm2Bumper)"}
          stroke={isOn(MASK.LB) ? "#f38ba8" : "rgba(180,190,254,0.24)"}
          strokeWidth="1.3"
        />
        <text x="122" y="45" textAnchor="middle" fill={isOn(MASK.LB) ? "#11111b" : "#cdd6f4"} fontSize="9.5" fontWeight="700" style={{ pointerEvents: "none" }}>
          LB · Voice
        </text>

        <path
          d="M 404 62 C 396 40, 362 32, 318 34 L 314 49 C 354 48, 384 54, 400 70 Z"
          fill={isOn(MASK.RB) ? "#89b4fa" : "url(#cm2Bumper)"}
          stroke={isOn(MASK.RB) ? "#89b4fa" : "rgba(180,190,254,0.24)"}
          strokeWidth="1.3"
        />
        <text x="358" y="45" textAnchor="middle" fill={isOn(MASK.RB) ? "#11111b" : "#cdd6f4"} fontSize="9.5" fontWeight="700" style={{ pointerEvents: "none" }}>
          RB · {profile.rb.label}
        </text>

        {/* Main Ergonomic Controller Chassis */}
        <path
          d="M 152 44
             C 198 38, 282 38, 328 44
             C 366 49, 396 63, 412 92
             C 430 128, 444 188, 434 234
             C 427 265, 405 278, 384 274
             C 365 270, 348 248, 334 222
             C 320 198, 304 188, 284 186
             L 196 186
             C 176 188, 160 198, 146 222
             C 132 248, 115 270, 96 274
             C 75 278, 53 265, 46 234
             C 36 188, 50 128, 68 92
             C 84 63, 114 49, 152 44 Z"
          fill="url(#cm2Body)"
          stroke={telemetry.connected ? "rgba(10,132,255,0.55)" : "rgba(255,255,255,0.16)"}
          strokeWidth="2"
        />

        {/* Subtle Sculpted Grip Panels */}
        <path
          d="M 70 124 C 54 162, 46 208, 56 238 C 63 259, 78 267, 94 264 C 110 260, 126 236, 138 212 C 120 192, 102 152, 70 124 Z"
          fill="url(#cm2Grip)"
          opacity="0.72"
        />
        <path
          d="M 410 124 C 426 162, 434 208, 424 238 C 417 259, 402 267, 386 264 C 370 260, 354 236, 342 212 C 360 192, 378 152, 410 124 Z"
          fill="url(#cm2Grip)"
          opacity="0.72"
        />

        {/* Upper Faceplate Seam */}
        <path
          d="M 155 47 C 202 56, 278 56, 325 47"
          fill="none"
          stroke="rgba(255,255,255,0.08)"
          strokeWidth="1.2"
        />

        {/* Center Guide / Xbox-style Logo Button */}
        <circle
          cx="240"
          cy="76"
          r="15"
          fill={isOn(MASK.GUIDE) ? "#30d158" : "#181920"}
          stroke={telemetry.connected ? "rgba(10,132,255,0.75)" : "rgba(255,255,255,0.22)"}
          strokeWidth="2"
        />
        <circle
          cx="240"
          cy="76"
          r="10"
          fill="none"
          stroke={isOn(MASK.GUIDE) ? "#ffffff" : "rgba(255,255,255,0.2)"}
          strokeWidth="1.2"
        />
        <text x="240" y="79" textAnchor="middle" fill="#f5f5f7" fontSize="8" fontWeight="800">
          M2
        </text>

        {/* View & Menu Buttons */}
        <rect
          x="194"
          y="96"
          width="20"
          height="13"
          rx="6.5"
          fill={isOn(MASK.BACK) ? "#0a84ff" : "#24252d"}
          stroke="rgba(255,255,255,0.24)"
          strokeWidth="1.1"
        />
        <text x="204" y="120" textAnchor="middle" fill="#8e8e98" fontSize="8">
          View
        </text>

        <rect
          x="266"
          y="96"
          width="20"
          height="13"
          rx="6.5"
          fill={isOn(MASK.START) ? "#0a84ff" : "#24252d"}
          stroke="rgba(255,255,255,0.24)"
          strokeWidth="1.1"
        />
        <text x="276" y="120" textAnchor="middle" fill="#8e8e98" fontSize="8">
          Menu
        </text>

        {/* Left Thumbstick (Mouse) */}
        <circle cx="132" cy="108" r="30" fill="url(#cm2Well)" stroke="rgba(255,255,255,0.14)" strokeWidth="1.5" />
        <g transform={`translate(${lxNorm * 14}, ${-lyNorm * 14})`}>
          <circle
            cx="132"
            cy="108"
            r="18"
            fill={isOn(MASK.L3) ? "#0a84ff" : "url(#cm2Cap)"}
            stroke={isOn(MASK.L3) ? "#82c4ff" : "rgba(255,255,255,0.34)"}
            strokeWidth="1.5"
          />
          <circle cx="132" cy="108" r="11" fill="none" stroke="rgba(255,255,255,0.15)" strokeWidth="1.2" />
        </g>
        <text x="132" y="148" textAnchor="middle" fill="#a6adc8" fontSize="8.5">
          L-Stick · {profile.mouse_on_right_stick ? "Arrows" : "Mouse"}
        </text>

        {/* Sculpted 8-Way D-Pad Dish (Scroll) */}
        <circle cx="182" cy="158" r="26" fill="#131419" stroke="rgba(255,255,255,0.1)" strokeWidth="1.2" />
        <path
          d="M 174 134 H 190 V 150 H 206 V 166 H 190 V 182 H 174 V 166 H 158 V 150 H 174 Z"
          fill="#262730"
          stroke="rgba(255,255,255,0.18)"
          strokeWidth="1.1"
        />
        <circle cx="182" cy="141" r="4" fill={isOn(MASK.DPAD_UP) ? "#0a84ff" : "rgba(255,255,255,0.12)"} />
        <circle cx="182" cy="175" r="4" fill={isOn(MASK.DPAD_DOWN) ? "#0a84ff" : "rgba(255,255,255,0.12)"} />
        <circle cx="165" cy="158" r="4" fill={isOn(MASK.DPAD_LEFT) ? "#0a84ff" : "rgba(255,255,255,0.12)"} />
        <circle cx="199" cy="158" r="4" fill={isOn(MASK.DPAD_RIGHT) ? "#0a84ff" : "rgba(255,255,255,0.12)"} />

        {/* Right Thumbstick (Arrows) */}
        <circle cx="298" cy="158" r="28" fill="url(#cm2Well)" stroke="rgba(255,255,255,0.14)" strokeWidth="1.5" />
        <g transform={`translate(${rxNorm * 13}, ${-ryNorm * 13})`}>
          <circle
            cx="298"
            cy="158"
            r="17"
            fill={isOn(MASK.R3) ? "#0a84ff" : "url(#cm2Cap)"}
            stroke={isOn(MASK.R3) ? "#82c4ff" : "rgba(255,255,255,0.34)"}
            strokeWidth="1.5"
          />
          <circle cx="298" cy="158" r="10.5" fill="none" stroke="rgba(255,255,255,0.15)" strokeWidth="1.2" />
        </g>
        <text x="298" y="197" textAnchor="middle" fill="#a6adc8" fontSize="8.5">
          R-Stick · {profile.mouse_on_right_stick ? "Mouse" : "Arrows"}
        </text>

        {/* ABXY Face Buttons Cluster */}
        <circle cx="352" cy="83" r="12" fill={isOn(MASK.Y) ? "#f9e2af" : "#1e1e2e"} stroke="#f9e2af" strokeWidth="1.6" />
        <text x="352" y="87" textAnchor="middle" fill={isOn(MASK.Y) ? "#11111b" : "#f9e2af"} fontSize="10.5" fontWeight="800">
          Y
        </text>

        <circle cx="327" cy="108" r="12" fill={isOn(MASK.X) ? "#89b4fa" : "#1e1e2e"} stroke="#89b4fa" strokeWidth="1.6" />
        <text x="327" y="112" textAnchor="middle" fill={isOn(MASK.X) ? "#11111b" : "#89b4fa"} fontSize="10.5" fontWeight="800">
          X
        </text>

        <circle cx="377" cy="108" r="12" fill={isOn(MASK.B) ? "#f38ba8" : "#1e1e2e"} stroke="#f38ba8" strokeWidth="1.6" />
        <text x="377" y="112" textAnchor="middle" fill={isOn(MASK.B) ? "#11111b" : "#f38ba8"} fontSize="10.5" fontWeight="800">
          B
        </text>

        <circle cx="352" cy="133" r="12" fill={isOn(MASK.A) ? "#a6e3a1" : "#1e1e2e"} stroke="#a6e3a1" strokeWidth="1.6" />
        <text x="352" y="137" textAnchor="middle" fill={isOn(MASK.A) ? "#11111b" : "#a6e3a1"} fontSize="10.5" fontWeight="800">
          A
        </text>
      </svg>
    </div>
  );
};
