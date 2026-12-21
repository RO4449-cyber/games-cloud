import { AnimatePresence, MotionConfig, motion } from "framer-motion";
import { Loader2, Stethoscope } from "lucide-react";
import { useEffect } from "react";
import { AttentionModal } from "./components/CloudDialogs";
import { CrashPrompt } from "./components/CrashPrompt";
import { Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { Activity as ActivityPage } from "./pages/Activity";
import { ComingSoon } from "./pages/ComingSoon";
import { GameDetail } from "./pages/GameDetail";
import { Library } from "./pages/Library";
import { SettingsPage } from "./pages/Settings";
import { useApp } from "./lib/store";
import { SetupWizard } from "./wizard/SetupWizard";

export default function App() {
  const { ready, settings, error, init } = useApp();
  useEffect(() => { init(); }, [init]);
  // Accent theme: CSS variables keyed off <html data-accent>, so every surface updates live.
  const accent = settings?.ui.accent ?? "cyan";
  useEffect(() => { document.documentElement.dataset.accent = accent; }, [accent]);

  if (!ready) {
    return <div className="grid h-full place-items-center"><Loader2 className="animate-spin text-muted" /></div>;
  }
  if (!settings) {
    return <div className="grid h-full place-items-center p-8 text-center text-sm text-rose-300">Failed to start: {error}</div>;
  }

  return (
    <MotionConfig reducedMotion={settings.ui.reduceMotion ? "always" : "user"}>
      <AnimatePresence mode="wait">
        {settings.onboardingComplete ? (
          <motion.div key="shell" className="h-full" initial={{ opacity: 0 }} animate={{ opacity: 1 }} transition={{ duration: 0.35 }}>
            <Shell />
          </motion.div>
        ) : (
          <motion.div key="wizard" className="h-full" exit={{ opacity: 0, scale: 0.98 }} transition={{ duration: 0.25 }}>
            <SetupWizard />
          </motion.div>
        )}
      </AnimatePresence>
      <Toasts />
      <CrashPrompt />
      <AttentionModal />
    </MotionConfig>
  );
}

function Shell() {
  const view = useApp((s) => s.view);
  const gameId = useApp((s) => s.gameId);
  return (
    <div className="relative flex h-full">
      <Sidebar />
      <main className="relative min-w-0 flex-1">
        <AnimatePresence mode="wait">
          <motion.div
            key={view === "game" ? `game-${gameId}` : view}
            className="absolute inset-0"
            initial={{ opacity: 0, y: 10, scale: 0.995, filter: "blur(4px)" }}
            animate={{ opacity: 1, y: 0, scale: 1, filter: "blur(0px)" }}
            exit={{ opacity: 0, y: -6, filter: "blur(2px)" }}
            transition={{ duration: 0.22, ease: [0.22, 1, 0.36, 1] }}
          >
            {(view === "library" || view === "favorites" || view === "recent") && <Library filter={view} />}
            {view === "game" && <GameDetail />}
            {view === "settings" && <SettingsPage />}
            {view === "activity" && <ActivityPage />}
            {view === "doctor" && (
              <ComingSoon title="Crash Doctor" phase={5} icon={<Stethoscope size={28} />}>
                When a game crashes, Games Cloud bundles the log tail, redacts secrets and asks your chosen AI for a diagnosis with 1-click fixes.
              </ComingSoon>
            )}
          </motion.div>
        </AnimatePresence>
      </main>
    </div>
  );
}
