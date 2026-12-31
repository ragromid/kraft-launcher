import React, { useEffect, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import { listen } from "@tauri-apps/api/event";
import {
  Cube,
  GameController,
  Package,
  ArrowsClockwise,
  SlidersHorizontal,
  WarningCircle,
  X,
  CaretRight,
  Question,
  DownloadSimple,
} from "@phosphor-icons/react";
import { api } from "./lib/api";
import type {
  AppConfig,
  GameLogEvent,
  LaunchCompatibilityCheck,
  LaunchProgressEvent,
  LauncherUpdateInfo,
  UpdateProgressEvent,
} from "./lib/types";
import { PixelAvatar } from "./components/PixelAvatar";
import { PlayView } from "./components/PlayView";
import { ModsView } from "./components/ModsView";
import { ServerSyncView } from "./components/ServerSyncView";
import { SettingsView } from "./components/SettingsView";
import { CreateProfileModal } from "./components/CreateProfileModal";
import { QuickStartTutorial } from "./components/QuickStartTutorial";
import { LoaderConflictModal } from "./components/LoaderConflictModal";

type NavTab = "play" | "mods" | "sync" | "settings";

export const App: React.FC = () => {
  const [tab, setTab] = useState<NavTab>("play");
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [loading, setLoading] = useState(true);
  const [globalError, setGlobalError] = useState<string | null>(null);
  const [createOpen, setCreateOpen] = useState(false);
  const [activeSkinUrl, setActiveSkinUrl] = useState<string | null>(null);
  const [tutorialOpen, setTutorialOpen] = useState<boolean>(() => {
    try {
      return localStorage.getItem("kraft_onboarding_v2") !== "1";
    } catch {
      return true;
    }
  });

  const [launching, setLaunching] = useState(false);
  const [runningProfileId, setRunningProfileId] = useState<string | null>(null);
  const [progress, setProgress] = useState<LaunchProgressEvent | null>(null);
  const [logs, setLogs] = useState<GameLogEvent[]>([]);
  const [conflict, setConflict] = useState<LaunchCompatibilityCheck | null>(null);
  const [switchingLoader, setSwitchingLoader] = useState(false);
  const [launcherVersion, setLauncherVersion] = useState("0.2.0");
  const [availableUpdate, setAvailableUpdate] = useState<LauncherUpdateInfo | null>(null);
  const [updateDismissed, setUpdateDismissed] = useState(false);
  const [updatingApp, setUpdatingApp] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<UpdateProgressEvent | null>(null);

  useEffect(() => {
    let active = true;
    Promise.all([api.getConfig(), api.getRunningProfileId(), api.getLauncherVersion()])
      .then(([cfg, runningId, ver]) => {
        if (!active) return;
        setConfig(cfg);
        setRunningProfileId(runningId);
        if (ver) setLauncherVersion(ver);
        if (cfg.settings.autoCheckUpdates !== false) {
          api
            .checkLauncherUpdate(null)
            .then((info) => {
              if (active && info.updateAvailable) {
                setAvailableUpdate(info);
              }
            })
            .catch(() => {
              // Silent background check (no error if repo not configured or offline)
            });
        }
      })
      .catch((e) => active && setGlobalError(String(e)))
      .finally(() => active && setLoading(false));

    const unsubs: (() => void)[] = [];
    listen<LaunchProgressEvent>("launch-progress", (ev) => {
      setProgress(ev.payload);
    }).then((fn) => unsubs.push(fn));

    listen<UpdateProgressEvent>("update-progress", (ev) => {
      setUpdateProgress(ev.payload);
    }).then((fn) => unsubs.push(fn));

    listen<GameLogEvent>("game-log", (ev) => {
      setLogs((prev) => {
        const next = prev.length > 1200 ? prev.slice(prev.length - 900) : prev;
        return [...next, ev.payload];
      });
    }).then((fn) => unsubs.push(fn));

    listen<string>("game-exited", () => {
      setRunningProfileId(null);
      setLaunching(false);
    }).then((fn) => unsubs.push(fn));

    return () => {
      active = false;
      unsubs.forEach((fn) => fn());
    };
  }, []);

  const activeAccount =
    config?.accounts.find((a) => a.id === config.activeAccountId) ??
    config?.accounts[0] ??
    null;
  const activeProfile =
    config?.profiles.find((p) => p.id === config.activeProfileId) ??
    config?.profiles[0] ??
    null;
  const runningProfile =
    config?.profiles.find((p) => p.id === runningProfileId) ?? null;

  useEffect(() => {
    if (!activeAccount) {
      setActiveSkinUrl(null);
      return;
    }
    let active = true;
    api
      .getAccountSkin(activeAccount.id)
      .then((url) => {
        if (active) setActiveSkinUrl(url);
      })
      .catch(() => {
        if (active) setActiveSkinUrl(null);
      });
    return () => {
      active = false;
    };
  }, [activeAccount?.id, activeAccount?.skinPath, activeAccount?.skinId]);

  const runDirectLaunch = async (profileId: string) => {
    setGlobalError(null);
    setLaunching(true);
    setProgress({
      stage: "prepare",
      message: "Подготовка к запуску...",
      current: 0,
      total: 100,
      percent: 4,
    });
    setLogs([]);
    try {
      await api.launchGame(profileId);
      setRunningProfileId(profileId);
    } catch (e) {
      setGlobalError(String(e));
      setProgress(null);
    } finally {
      setLaunching(false);
    }
  };

  const handleLaunch = async (profileId: string) => {
    setGlobalError(null);
    setLaunching(true);
    setProgress({
      stage: "compat",
      message: "Проверка загрузчика и версии сервера...",
      current: 0,
      total: 100,
      percent: 2,
    });
    try {
      const check = await api.checkLaunchCompatibility(profileId);
      if (!check.compatible) {
        // Block launch and prompt the user to switch to the server's required loader/version
        setProgress(null);
        setLaunching(false);
        setConflict(check);
        return;
      }
    } catch {
      // If compatibility check couldn't run, fall through (launch_game also enforces server compatibility)
    }
    await runDirectLaunch(profileId);
  };

  const handleResolveConflictAndPlay = async () => {
    if (!conflict) return;
    setSwitchingLoader(true);
    setGlobalError(null);
    try {
      const updatedCfg = await api.prepareProfileForServer({
        serverAddress: conflict.serverAddress ?? activeProfile?.serverAddress ?? "",
        mcVersion: conflict.serverMcVersion ?? conflict.clientMcVersion,
        loader: conflict.serverLoader ?? conflict.clientLoader,
        serverSyncUrl: activeProfile?.serverSyncUrl ?? null,
      });
      setConfig(updatedCfg);
      setConflict(null);
      const nextProfileId = updatedCfg.activeProfileId ?? updatedCfg.profiles[0]?.id;
      if (nextProfileId) {
        await runDirectLaunch(nextProfileId);
      }
    } catch (e) {
      setGlobalError(String(e));
    } finally {
      setSwitchingLoader(false);
    }
  };

  const handleStop = async () => {
    try {
      await api.stopGame();
      setRunningProfileId(null);
    } catch (e) {
      setGlobalError(String(e));
    }
  };

  const handleInstallUpdate = async (info: LauncherUpdateInfo) => {
    if (!info.downloadUrl || updatingApp) return;
    setGlobalError(null);
    setUpdatingApp(true);
    setUpdateProgress({
      stage: "downloading",
      message: `Подготовка обновления v${info.latestVersion}...`,
      downloaded: 0,
      total: 0,
      percent: 4,
    });
    try {
      await api.installLauncherUpdate({
        downloadUrl: info.downloadUrl,
        assetName: info.assetName,
        sha256: info.sha256,
      });
    } catch (e) {
      setGlobalError(String(e));
      setUpdatingApp(false);
      setUpdateProgress(null);
    }
  };

  if (loading || !config) {
    return (
      <div className="min-h-[100dvh] w-full bg-[#090B0F] flex items-center justify-center">
        <div className="w-72 space-y-3">
          <div className="h-5 w-36 rounded bg-white/10 animate-pulse" />
          <div className="h-2 w-full rounded bg-white/5 animate-pulse" />
          {globalError && (
            <p className="text-xs text-red-400 font-mono mt-4">{globalError}</p>
          )}
        </div>
      </div>
    );
  }

  const navItems: { id: NavTab; label: string; icon: React.ReactNode }[] = [
    { id: "play", label: "Запуск", icon: <GameController size={18} weight="duotone" /> },
    { id: "mods", label: "Моды", icon: <Package size={18} weight="duotone" /> },
    { id: "sync", label: "Сервер", icon: <ArrowsClockwise size={18} weight="duotone" /> },
    { id: "settings", label: "Настройки", icon: <SlidersHorizontal size={18} weight="duotone" /> },
  ];

  return (
    <div className="relative h-[100dvh] w-full bg-[#090B0F] text-zinc-100 grid grid-cols-[214px_1fr] overflow-hidden">
      {/* Tactile fixed analog film noise overlay */}
      <div className="fixed inset-0 z-50 pointer-events-none noise-overlay" aria-hidden="true" />

      {/* Left Glass Navigation Rail */}
      <nav className="relative border-r border-white/[0.08] bg-[#0A0D13] flex flex-col justify-between select-none overflow-hidden">
        {/* Subtle ambient emerald top glow */}
        <div
          className="pointer-events-none absolute -top-20 -left-16 h-48 w-48 rounded-full bg-emerald-500/[0.11] blur-3xl"
          aria-hidden="true"
        />

        <div className="relative z-10">
          {/* Brand Header */}
          <div className="px-5 py-5 flex items-center gap-3 border-b border-white/[0.07]">
            <div className="h-9 w-9 rounded-xl bg-gradient-to-br from-emerald-400/25 via-emerald-500/15 to-emerald-600/10 border border-emerald-400/35 flex items-center justify-center text-emerald-300 shadow-[inset_0_1px_0_rgba(255,255,255,0.2)]">
              <Cube size={20} weight="duotone" />
            </div>
            <div>
              <div className="text-[15px] font-bold tracking-tight text-white leading-none">
                KRAFT
              </div>
              <div className="text-[10px] font-mono tracking-wider text-emerald-400/75 mt-1">
                LAUNCHER v{launcherVersion}
              </div>
            </div>
          </div>

          {/* Nav Links */}
          <div className="p-3 space-y-1 mt-1">
            {navItems.map((item) => {
              const isActive = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  className={`relative w-full flex items-center gap-3 rounded-xl px-3.5 py-2.5 text-[13px] font-medium transition-colors ${
                    isActive
                      ? "text-emerald-200"
                      : "text-zinc-400 hover:text-zinc-100 hover:bg-white/[0.035]"
                  }`}
                >
                  {isActive && (
                    <motion.div
                      layoutId="navPill"
                      transition={{ type: "spring", stiffness: 300, damping: 28 }}
                      className="absolute inset-0 rounded-xl bg-gradient-to-r from-emerald-500/[0.16] to-emerald-500/[0.05] border border-emerald-400/30 shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]"
                    >
                      <span className="absolute left-0 top-2 bottom-2 w-[3px] rounded-r-full bg-emerald-400" />
                    </motion.div>
                  )}
                  <span className="relative z-10">{item.icon}</span>
                  <span className="relative z-10">{item.label}</span>
                </button>
              );
            })}
          </div>
        </div>

        {/* Bottom Dock: Quick Start + Live Running Indicator + Player Identity Card */}
        <div className="relative z-10 p-3 space-y-2.5 border-t border-white/[0.07] bg-[#090B10]/70">
          <button
            type="button"
            onClick={() => setTutorialOpen(true)}
            className="w-full flex items-center gap-2.5 rounded-xl border border-white/[0.07] bg-white/[0.025] px-3 py-2 text-xs font-medium text-zinc-300 hover:text-white hover:bg-white/[0.06] hover:border-white/15 transition-all text-left"
          >
            <Question size={16} weight="duotone" className="text-emerald-400 shrink-0" />
            <span>Быстрый старт</span>
          </button>

          <AnimatePresence>
            {runningProfile && (
              <motion.button
                type="button"
                initial={{ opacity: 0, y: 8 }}
                animate={{ opacity: 1, y: 0 }}
                exit={{ opacity: 0, y: 8 }}
                onClick={() => setTab("play")}
                className="w-full flex items-center justify-between gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-3 py-2 text-left hover:bg-emerald-500/15 transition-colors"
              >
                <div className="flex items-center gap-2 min-w-0">
                  <span className="relative flex h-2 w-2 shrink-0">
                    <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-75" />
                    <span className="relative inline-flex rounded-full h-2 w-2 bg-emerald-400" />
                  </span>
                  <div className="min-w-0">
                    <div className="text-[10px] uppercase tracking-wider font-semibold text-emerald-300 leading-none">
                      В игре
                    </div>
                    <div className="text-xs font-medium text-zinc-100 truncate mt-0.5">
                      {runningProfile.name}
                    </div>
                  </div>
                </div>
              </motion.button>
            )}
          </AnimatePresence>

          <button
            type="button"
            onClick={() => setTab("settings")}
            className="group w-full flex items-center justify-between gap-2 rounded-xl glass-panel px-2.5 py-2.5 hover:border-white/20 transition-all text-left active:scale-[0.98]"
          >
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="rounded-lg overflow-hidden ring-1 ring-white/15 shrink-0">
                <PixelAvatar
                  username={activeAccount?.username ?? "Player"}
                  skinDataUrl={activeSkinUrl}
                  skinId={activeAccount?.skinId}
                  size={32}
                />
              </div>
              <div className="min-w-0">
                <div className="text-xs font-semibold text-zinc-100 truncate">
                  {activeAccount?.username ?? "Player"}
                </div>
                <div className="flex items-center gap-1.5 mt-0.5">
                  <span className="h-1.5 w-1.5 rounded-full bg-emerald-400/80" />
                  <span className="text-[10px] font-mono text-zinc-400">Оффлайн</span>
                </div>
              </div>
            </div>
            <CaretRight
              size={13}
              className="text-zinc-500 group-hover:text-zinc-200 group-hover:translate-x-0.5 transition-all shrink-0"
            />
          </button>
        </div>
      </nav>

      {/* Main Content Workspace */}
      <main className="relative flex flex-col min-h-0 overflow-hidden bg-[#090B0F]">
        {availableUpdate?.updateAvailable && !updateDismissed && (
          <div className="flex flex-wrap items-center justify-between gap-3 bg-emerald-500/12 border-b border-emerald-500/30 px-6 py-2.5 text-xs text-emerald-100">
            <div className="flex items-center gap-2.5 min-w-0 flex-1">
              <DownloadSimple size={16} weight="bold" className="text-emerald-400 shrink-0" />
              <div className="min-w-0">
                <span className="font-semibold text-white">
                  Доступно обновление v{availableUpdate.latestVersion}
                </span>
                {updateProgress ? (
                  <span className="ml-2 font-mono text-emerald-300">
                    {updateProgress.message} ({Math.round(updateProgress.percent)}%)
                  </span>
                ) : (
                  <span className="ml-2 text-emerald-200/80">
                    Текущая версия: v{availableUpdate.currentVersion}
                  </span>
                )}
              </div>
            </div>
            <div className="flex items-center gap-2 shrink-0">
              <button
                type="button"
                disabled={updatingApp}
                onClick={() => handleInstallUpdate(availableUpdate)}
                className="flex items-center gap-1.5 rounded-lg bg-emerald-400 px-3 py-1 text-xs font-bold text-zinc-950 hover:bg-emerald-300 disabled:opacity-50 active:scale-[0.98] transition-all"
              >
                <DownloadSimple size={13} weight="bold" />
                {updatingApp ? "Обновление..." : "Обновить и перезапустить"}
              </button>
              {!updatingApp && (
                <button
                  type="button"
                  onClick={() => setUpdateDismissed(true)}
                  className="p-1 text-emerald-300/80 hover:text-white"
                  aria-label="Скрыть"
                >
                  <X size={14} />
                </button>
              )}
            </div>
          </div>
        )}

        {globalError && (
          <div className="flex items-center justify-between gap-3 bg-red-500/12 border-b border-red-500/30 px-6 py-2.5 text-xs text-red-200">
            <div className="flex items-center gap-2 min-w-0">
              <WarningCircle size={16} className="text-red-400 shrink-0" />
              <span className="truncate">{globalError}</span>
            </div>
            <button
              type="button"
              onClick={() => setGlobalError(null)}
              className="p-1 text-red-300 hover:text-white shrink-0"
            >
              <X size={14} />
            </button>
          </div>
        )}

        <div className="flex-1 min-h-0 overflow-hidden">
          {tab === "play" && (
            <PlayView
              config={config}
              activeProfile={activeProfile}
              runningProfileId={runningProfileId}
              launching={launching}
              progress={progress}
              logs={logs}
              onClearLogs={() => setLogs([])}
              onConfigChange={setConfig}
              onOpenCreate={() => setCreateOpen(true)}
              onLaunch={handleLaunch}
              onStop={handleStop}
              onNavigate={setTab}
            />
          )}
          {tab === "mods" && <ModsView activeProfile={activeProfile} />}
          {tab === "sync" && (
            <ServerSyncView activeProfile={activeProfile} onConfigChange={setConfig} />
          )}
          {tab === "settings" && (
            <SettingsView
              config={config}
              activeSkinUrl={activeSkinUrl}
              launcherVersion={launcherVersion}
              availableUpdate={availableUpdate}
              updatingApp={updatingApp}
              updateProgress={updateProgress}
              onUpdateFound={(info) => {
                setAvailableUpdate(info);
                setUpdateDismissed(false);
              }}
              onInstallUpdate={handleInstallUpdate}
              onConfigChange={setConfig}
              onSkinUpdated={setActiveSkinUrl}
            />
          )}
        </div>
      </main>

      <AnimatePresence>
        {createOpen && (
          <CreateProfileModal
            onClose={() => setCreateOpen(false)}
            onCreated={(cfg) => {
              setConfig(cfg);
              setCreateOpen(false);
              setTab("play");
            }}
          />
        )}
      </AnimatePresence>

      <AnimatePresence>
        {tutorialOpen && (
          <QuickStartTutorial
            config={config}
            activeAccount={activeAccount}
            activeSkinUrl={activeSkinUrl}
            activeProfile={activeProfile}
            onConfigChange={setConfig}
            onSkinUpdated={setActiveSkinUrl}
            onClose={() => setTutorialOpen(false)}
            onConnectAndPlay={(pid) => {
              setTab("play");
              handleLaunch(pid);
            }}
          />
        )}
      </AnimatePresence>

      <AnimatePresence>
        {conflict && (
          <LoaderConflictModal
            conflict={conflict}
            switching={switchingLoader}
            onSwitchAndPlay={handleResolveConflictAndPlay}
            onCancel={() => setConflict(null)}
          />
        )}
      </AnimatePresence>
    </div>
  );
};

export default App;
