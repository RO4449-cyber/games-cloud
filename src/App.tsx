import { AnimatePresence, MotionConfig, motion } from "framer-motion";
import { Loader2 } from "lucide-react";
import { Fragment, useEffect, useLayoutEffect, useRef } from "react";
import { Backdrop } from "./components/Backdrop";
import { BigPicture } from "./components/BigPicture";
import { AttentionModal } from "./components/CloudDialogs";
import { ConfirmHost } from "./components/Confirm";
import { CrashPrompt } from "./components/CrashPrompt";
import { Palette } from "./components/Palette";
import { SignInSheet } from "./components/SignInSheet";
import { Sidebar } from "./components/Sidebar";
import { Toasts } from "./components/Toasts";
import { Activity as ActivityPage } from "./pages/Activity";
import { CrashDoctor } from "./pages/CrashDoctor";
import { GameDetail } from "./pages/GameDetail";
import { Library } from "./pages/Library";
import { SettingsPage } from "./pages/Settings";
import { Stats } from "./pages/Stats";
import { setFullscreen } from "./lib/api";
import { useGamepad } from "./lib/gamepad";
import { useApp } from "./lib/store";
import { useUpdates } from "./lib/updates";
import { applyTheme } from "./lib/themes";
import { BANNER_H, Tour, TutorialBanner, TutorialOffer } from "./tour/Tour";
import { SetupWizard } from "./wizard/SetupWizard";

export default function App() {
  const { ready, settings, error, init } = useApp();
  useEffect(() => { init(); }, [init]);
  const { sandbox, world } = useApp();
  // CSS variables keyed off <html data-theme data-accent>, so every surface updates live.
  const theme = settings?.ui.theme;
  const accent = settings?.ui.accent;
  const glass = settings?.ui.glass !== false;
  const still = settings?.ui.reduceMotion;
  useLayoutEffect(() => { if (theme && accent) applyTheme(theme, accent, glass, !still); }, [theme, accent, glass, still]);
  // On the root, because dialogs are portaled to <body>: they and the drawer stay below the banner.
  useLayoutEffect(() => { document.documentElement.style.setProperty("--banner-h", sandbox ? `${BANNER_H}px` : "0px"); }, [sandbox]);
  useGamepad(!!settings?.ui.gamepadNavigation && !!settings?.onboardingComplete);

  // Once per launch, a little after startup. Only looks; installing is always the user's click.
  const autoUpdate = !!settings?.onboardingComplete && settings.ui.checkUpdates && !sandbox;
  const checked = useRef(false);
  useEffect(() => {
    if (!autoUpdate || checked.current) return;
    const t = setTimeout(() => { checked.current = true; void useUpdates.getState().check(); }, 8000);
    return () => clearTimeout(t);
  }, [autoUpdate]);

  const bigPicture = useApp((s) => s.bigPicture);
  const wasBig = useRef(false);
  useEffect(() => {
    if (wasBig.current === bigPicture) return;
    wasBig.current = bigPicture;
    setFullscreen(bigPicture).catch((e) => useApp.getState().toast(`Couldn't change to full screen: ${e}`, "error"));
  }, [bigPicture]);

  if (!ready) {
    return <div className="grid h-full place-items-center"><Loader2 className="animate-spin text-muted" /></div>;
  }
  if (!settings) {
    return <div className="grid h-full place-items-center p-8 text-center text-sm text-rose-300">Failed to start: {error}</div>;
  }

  return (
    <MotionConfig reducedMotion={settings.ui.reduceMotion ? "always" : "user"}>
      {/* Keyed on the backend: entering or leaving the tutorial remounts everything, so no
          component carries demo data into the real app or the other way round. */}
      <Fragment key={world}>
        <div aria-hidden className="ambient pointer-events-none fixed inset-0" />
        {settings.onboardingComplete && settings.ui.liveBackground !== false && glass && <Backdrop />}
        <div className="relative flex h-full flex-col">
          {sandbox && <TutorialBanner />}
          <div className="min-h-0 flex-1" inert={bigPicture}>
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
          </div>
        </div>
        <AnimatePresence>{bigPicture && <BigPicture key="big" />}</AnimatePresence>
        <Toasts />
        <Palette />
        <CrashPrompt />
        <AttentionModal />
        <SignInSheet />
        <TutorialOffer />
        <ConfirmHost />
        <Tour />
      </Fragment>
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
            initial={{ opacity: 0, y: 8 }}
            animate={{ opacity: 1, y: 0 }}
            exit={{ opacity: 0, y: -4 }}
            transition={{ duration: 0.2, ease: [0.22, 1, 0.36, 1] }}
          >
            {(view === "library" || view === "favorites" || view === "recent") && <Library filter={view} />}
            {view === "game" && <GameDetail />}
            {view === "settings" && <SettingsPage />}
            {view === "activity" && <ActivityPage />}
            {view === "stats" && <Stats />}
            {view === "doctor" && <CrashDoctor />}
          </motion.div>
        </AnimatePresence>
      </main>
    </div>
  );
}
