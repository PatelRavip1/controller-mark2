import React from "react";
import { Dashboard } from "./windows/Dashboard";
import { WheelOverlay } from "./windows/WheelOverlay";
import { VoiceHud } from "./windows/VoiceHud";

export const App: React.FC = () => {
  const mode = new URLSearchParams(window.location.search).get("window");

  if (mode === "wheel") {
    return <WheelOverlay />;
  }
  if (mode === "voice-hud") {
    return <VoiceHud />;
  }

  document.body.classList.add("window-main");
  return <Dashboard />;
};

export default App;
