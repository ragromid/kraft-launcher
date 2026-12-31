import React, { useEffect, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import {
  Play,
  Stop,
  Plus,
  Trash,
  TerminalWindow,
  GlobeHemisphereWest,
  HardDrives,
  CaretDown,
  CaretUp,
  Lightning,
  PlugsConnected,
} from "@phosphor-icons/react";
import { api, formatLoaderLabel } from "../lib/api";
import type {
  AppConfig,
  GameLogEvent,
  LaunchProgressEvent,
  Profile,
} from "../lib/types";
import { VoxelSceneCanvas } from "./VoxelSceneCanvas";
import { MinecraftPanoramaCanvas } from "./MinecraftPanoramaCanvas";
import { LoaderCrest } from "./LoaderCrest";

interface PlayViewProps {
  config: AppConfig;
  activeProfile: Profile | null;
  runningProfileId: string | null;
  launching: boolean;
  progress: LaunchProgressEvent | null;
  logs: GameLogEvent[];
  onClearLogs: () => void;
  onConfigChange: (cfg: AppConfig) => void;
  onOpenCreate: () => void;
  onLaunch: (profileId: string) => void;
  onStop: () => void;
  onNavigate: (tab: "play" | "mods" | "sync" | "settings") => void;
}

const panoramaCache = new Map<string, string[]>();

export const PlayView: React.FC<PlayViewProps> = ({
  config,
  activeProfile,
  runningProfileId,
  launching,
  progress,
  logs,
  onClearLogs,
  onConfigChange,
  onOpenCreate,
  onLaunch,
  onStop,
}) => {
  const [ramDraft, setRamDraft] = useState(6144);
  const [serverDraft, setServerDraft] = useState("");
  const [showConsole, setShowConsole] = useState(false);
  const [panoramaFaces, setPanoramaFaces] = useState<string[] | null>(null);
  const logEndRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (!activeProfile) return;
    setRamDraft(activeProfile.ramMb);
    setServerDraft(activeProfile.serverAddress ?? "");
  }, [activeProfile?.id]);

  useEffect(() => {
    if (!activeProfile) {
      setPanoramaFaces(null);
      return;
    }
    const cacheKey = activeProfile.customVersionId ?? activeProfile.mcVersion;
    const cached = panoramaCache.get(cacheKey);
    if (cached) {
      setPanoramaFaces(cached);
      return;
    }
    let active = true;
    api
      .getProfilePanorama(activeProfile.id)
      .then((faces) => {
        if (!active) return;
        if (faces.length === 6) {
          panoramaCache.set(cacheKey, faces);
          setPanoramaFaces(faces);
        }
      })
      .catch(() => {
        if (active) setPanoramaFaces(null);
      });
    return () => {
      active = false;
    };
  }, [activeProfile?.id, activeProfile?.mcVersion, activeProfile?.customVersionId]);

  useEffect(() => {
    if (showConsole) {
      logEndRef.current?.scrollIntoView({ behavior: "smooth" });
    }
  }, [logs.length, showConsole]);

  const persistProfile = async (nextRam = ramDraft, nextServer = serverDraft) => {
    if (!activeProfile) return;
    const cleanAddr = nextServer.trim() || null;
    if (
      nextRam === activeProfile.ramMb &&
      cleanAddr === (activeProfile.serverAddress ?? null) &&
      Boolean(cleanAddr) === activeProfile.autoConnect &&
      Boolean(cleanAddr) === Boolean(activeProfile.autoSyncFromServer)
    ) {
      return;
    }
    const updated: Profile = {
      ...activeProfile,
      ramMb: nextRam,
      serverAddress: cleanAddr,
      autoConnect: Boolean(cleanAddr),
      autoSyncFromServer: Boolean(cleanAddr),
    };
    const cfg = await api.updateProfile(updated);
    onConfigChange(cfg);
  };

  const handleOneClickPlay = async () => {
    if (!activeProfile) return;
    await persistProfile(ramDraft, serverDraft);
    onLaunch(activeProfile.id);
  };

  const handleSelectProfile = async (id: string) => {
    const cfg = await api.setActiveProfile(id);
    onConfigChange(cfg);
  };

  const handleDeleteProfile = async (e: React.MouseEvent, id: string) => {
    e.stopPropagation();
    const cfg = await api.deleteProfile(id);
    onConfigChange(cfg);
  };

  const isThisRunning = Boolean(activeProfile && runningProfileId === activeProfile.id);
  const latestLog = logs.length > 0 ? logs[logs.length - 1] : null;

  return (
    <div className="grid grid-cols-1 md:grid-cols-[260px_1fr] h-full min-h-0">
      {/* Left column: Clean Profile Switcher */}
      <aside className="border-r border-white/[0.07] bg-[#0B0E14]/95 flex flex-col min-h-0">
        <div className="flex items-center justify-between px-4 py-4 border-b border-white/[0.07]">
          <h2 className="text-[11px] font-semibold uppercase tracking-[0.14em] text-zinc-400">
            Профили
          </h2>
          <button
            type="button"
            onClick={onOpenCreate}
            className="h-7 w-7 rounded-lg bg-emerald-500/15 border border-emerald-500/35 flex items-center justify-center text-emerald-300 hover:bg-emerald-500/25 transition-all active:scale-[0.95]"
            title="Создать или импортировать профиль"
          >
            <Plus size={14} weight="bold" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-2.5 space-y-1.5">
          {config.profiles.length === 0 ? (
            <div className="rounded-xl border border-dashed border-white/10 bg-white/[0.015] p-6 text-center mt-4">
              <p className="text-xs text-zinc-400">Нет профилей</p>
              <button
                type="button"
                onClick={onOpenCreate}
                className="mt-3 text-xs font-semibold text-emerald-400 hover:text-emerald-300"
              >
                Создать профиль
              </button>
            </div>
          ) : (
            config.profiles.map((p) => {
              const selected = p.id === activeProfile?.id;
              const running = p.id === runningProfileId;
              return (
                <button
                  key={p.id}
                  type="button"
                  onClick={() => handleSelectProfile(p.id)}
                  className={`group relative w-full text-left rounded-xl px-3 py-2.5 transition-colors ${
                    selected
                      ? "text-zinc-100"
                      : "text-zinc-400 hover:text-zinc-200 hover:bg-white/[0.03]"
                  }`}
                >
                  {selected && (
                    <motion.div
                      layoutId="activeProfileBg"
                      transition={{ type: "spring", stiffness: 280, damping: 28 }}
                      className="absolute inset-0 rounded-xl bg-gradient-to-r from-emerald-500/[0.11] via-[#171C26] to-[#141821] border border-white/[0.12] shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]"
                    >
                      <span className="absolute left-0 top-2.5 bottom-2.5 w-[3px] rounded-r-full bg-emerald-400" />
                    </motion.div>
                  )}

                  <div className="relative flex items-center justify-between gap-2.5">
                    <div className="flex items-center gap-2.5 min-w-0">
                      <div
                        className={`h-9 w-9 rounded-lg flex items-center justify-center shrink-0 border transition-colors ${
                          selected
                            ? "bg-[#0D1117]/90 border-emerald-500/30"
                            : "bg-[#11151D] border-white/[0.06] group-hover:border-white/12"
                        }`}
                      >
                        <LoaderCrest loader={p.loader} size={19} />
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-1.5">
                          <span className="text-[13px] font-semibold truncate">{p.name}</span>
                          {running && (
                            <span className="relative flex h-2 w-2 shrink-0">
                              <span className="animate-ping absolute inline-flex h-full w-full rounded-full bg-emerald-400 opacity-75" />
                              <span className="relative inline-flex rounded-full h-2 w-2 bg-emerald-400" />
                            </span>
                          )}
                        </div>
                        <div className="flex items-center gap-1.5 mt-0.5">
                          <span className="font-mono text-[11px] text-zinc-400">{p.mcVersion}</span>
                          <span className="text-zinc-600 text-[10px]">•</span>
                          <span className="text-[11px] text-emerald-400/90 font-medium truncate">
                            {formatLoaderLabel(p.loader)}
                          </span>
                          {p.serverAddress && (
                            <span title={p.serverAddress} className="inline-flex shrink-0 ml-0.5">
                              <PlugsConnected size={11} className="text-zinc-500" />
                            </span>
                          )}
                        </div>
                      </div>
                    </div>

                    {config.profiles.length > 1 && (
                      <span
                        role="button"
                        tabIndex={0}
                        onClick={(e) => handleDeleteProfile(e, p.id)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            handleDeleteProfile(e as unknown as React.MouseEvent, p.id);
                          }
                        }}
                        className="opacity-0 group-hover:opacity-100 p-1.5 rounded-lg text-zinc-500 hover:text-red-400 hover:bg-red-500/12 transition-all shrink-0"
                        title="Удалить профиль"
                      >
                        <Trash size={14} />
                      </span>
                    )}
                  </div>
                </button>
              );
            })
          )}
        </div>
      </aside>

      {/* Right column: Full-bleed Panorama + One-Click Play Experience */}
      <section className="flex flex-col min-h-0 overflow-hidden bg-[#090B0F]">
        {!activeProfile ? (
          <div className="flex-1 flex flex-col items-center justify-center p-8 text-center">
            <h2 className="text-lg font-semibold text-zinc-200">Выберите или создайте профиль</h2>
            <button
              type="button"
              onClick={onOpenCreate}
              className="mt-5 flex items-center gap-2 rounded-xl bg-emerald-500 px-5 py-2.5 text-sm font-semibold text-zinc-950 hover:bg-emerald-400 active:scale-[0.98] transition-all"
            >
              <Plus size={16} weight="bold" />
              Создать профиль
            </button>
          </div>
        ) : (
          <>
            {/* Full-canvas spinning Minecraft Panorama Stage */}
            <div className="relative flex-1 min-h-0 flex flex-col justify-between overflow-hidden">
              <div className="absolute inset-0 z-0">
                {panoramaFaces ? (
                  <MinecraftPanoramaCanvas faces={panoramaFaces} />
                ) : (
                  <VoxelSceneCanvas theme="overworld" />
                )}
              </div>

              {/* Top status strip */}
              <div className="relative z-10 flex flex-wrap items-center gap-2 px-7 pt-6">
                <span className="inline-flex items-center gap-1.5 rounded-full border border-emerald-400/35 bg-[#090B0F]/65 backdrop-blur-md px-3 py-1 text-[11px] font-mono font-medium text-emerald-300">
                  <span
                    className={`h-1.5 w-1.5 rounded-full ${
                      isThisRunning ? "bg-emerald-400 animate-pulse" : "bg-emerald-500/80"
                    }`}
                  />
                  MC {activeProfile.mcVersion}
                </span>
                <span className="inline-flex items-center gap-1.5 rounded-full border border-white/[0.14] bg-[#090B0F]/60 backdrop-blur-md px-3 py-1 text-[11px] font-medium text-zinc-100">
                  <LoaderCrest loader={activeProfile.loader} size={13} />
                  {formatLoaderLabel(activeProfile.loader)}
                </span>
                {(config.settings.turboMode ?? true) && (
                  <span className="inline-flex items-center gap-1 rounded-full border border-emerald-400/30 bg-[#090B0F]/60 backdrop-blur-md px-3 py-1 text-[11px] font-medium text-emerald-300">
                    <Lightning size={11} weight="fill" />
                    GPU + ZGC
                  </span>
                )}
              </div>

              {/* Bottom Hero Dock: Profile + Auto-save Server/RAM + SINGLE PLAY BUTTON */}
              <div className="relative z-10 px-7 pb-7 space-y-4">
                <div className="flex flex-col lg:flex-row lg:items-end lg:justify-between gap-6">
                  <div className="min-w-0">
                    <div className="flex items-center gap-4">
                      <div className="h-14 w-14 rounded-2xl glass-panel flex items-center justify-center shrink-0">
                        <LoaderCrest loader={activeProfile.loader} size={30} />
                      </div>
                      <div className="min-w-0">
                        <h1 className="text-4xl font-bold tracking-tight text-white leading-tight truncate drop-shadow-[0_2px_12px_rgba(0,0,0,0.8)]">
                          {activeProfile.name}
                        </h1>
                        <p className="text-xs text-zinc-200/85 mt-1 drop-shadow-[0_1px_6px_rgba(0,0,0,0.85)]">
                          {serverDraft.trim()
                            ? `Автоопрос модов, установка и вход на ${serverDraft.trim()}`
                            : "Автоустановка Java, версий и запуск в один клик"}
                        </p>
                      </div>
                    </div>
                  </div>

                  {/* THE ONE PLAY BUTTON */}
                  <div className="shrink-0">
                    {isThisRunning ? (
                      <button
                        type="button"
                        onClick={onStop}
                        className="flex items-center justify-center gap-3 min-w-[220px] rounded-2xl bg-gradient-to-b from-red-500 to-red-600 px-10 py-4 text-base font-bold text-white hover:from-red-400 hover:to-red-500 transition-all active:scale-[0.97] shadow-[inset_0_1px_0_rgba(255,255,255,0.28),0_14px_36px_-8px_rgba(239,68,68,0.6)]"
                      >
                        <Stop size={20} weight="fill" />
                        Остановить
                      </button>
                    ) : (
                      <button
                        type="button"
                        disabled={launching || runningProfileId !== null}
                        onClick={handleOneClickPlay}
                        className="group flex items-center justify-center gap-3 min-w-[230px] rounded-2xl bg-gradient-to-b from-emerald-400 via-emerald-500 to-emerald-600 px-11 py-4 text-base font-bold tracking-tight text-zinc-950 hover:from-emerald-300 hover:to-emerald-500 disabled:opacity-45 transition-all active:scale-[0.97] shadow-[inset_0_1px_0_rgba(255,255,255,0.45),0_16px_40px_-8px_rgba(16,185,129,0.65)]"
                      >
                        <Play
                          size={20}
                          weight="fill"
                          className="transition-transform group-hover:translate-x-0.5"
                        />
                        {launching ? "Подготовка..." : "Играть"}
                      </button>
                    )}
                  </div>
                </div>

                {/* Live Automatic Pipeline Progress Bar */}
                <AnimatePresence>
                  {progress && (launching || progress.percent < 100) && (
                    <motion.div
                      initial={{ opacity: 0, y: 8 }}
                      animate={{ opacity: 1, y: 0 }}
                      exit={{ opacity: 0, y: -4 }}
                      transition={{ type: "spring", stiffness: 220, damping: 24 }}
                      className="rounded-xl glass-panel px-4 py-3"
                    >
                      <div className="flex items-center justify-between text-xs mb-2">
                        <span className="text-zinc-100 font-medium truncate">
                          {progress.message}
                        </span>
                        <span className="font-mono text-emerald-300 font-semibold shrink-0 ml-3 tabular-nums">
                          {Math.round(progress.percent)}%
                        </span>
                      </div>
                      <div className="h-1.5 w-full rounded-full bg-white/[0.1] overflow-hidden">
                        <motion.div
                          className="h-full bg-gradient-to-r from-emerald-500 to-emerald-300 rounded-full"
                          initial={false}
                          animate={{
                            width: `${Math.min(100, Math.max(2, progress.percent))}%`,
                          }}
                          transition={{ type: "spring", stiffness: 120, damping: 20 }}
                        />
                      </div>
                    </motion.div>
                  )}
                </AnimatePresence>

                {/* Minimal Auto-Saving Glass Strip: Server IP + RAM (ZERO Save Buttons!) */}
                <div className="rounded-2xl glass-panel px-5 py-3.5 grid grid-cols-1 lg:grid-cols-[1.3fr_1fr] gap-4 items-center">
                  <div className="flex items-center gap-3 min-w-0">
                    <GlobeHemisphereWest
                      size={17}
                      weight="duotone"
                      className="text-emerald-400 shrink-0"
                    />
                    <input
                      type="text"
                      value={serverDraft}
                      onChange={(e) => setServerDraft(e.target.value)}
                      onBlur={() => persistProfile(ramDraft, serverDraft)}
                      onKeyDown={(e) => {
                        if (e.key === "Enter") {
                          persistProfile(ramDraft, serverDraft);
                        }
                      }}
                      placeholder="Адрес сервера (например, 92.6.89.48) — пусто для одиночной игры"
                      className="w-full bg-transparent text-xs font-mono text-zinc-100 placeholder:text-zinc-500 focus:outline-none"
                    />
                  </div>

                  <div className="flex items-center gap-3 lg:border-l lg:border-white/[0.08] lg:pl-4">
                    <HardDrives size={16} weight="duotone" className="text-zinc-400 shrink-0" />
                    <input
                      type="range"
                      min={2048}
                      max={16384}
                      step={512}
                      value={ramDraft}
                      onChange={(e) => setRamDraft(Number(e.target.value))}
                      onMouseUp={() => persistProfile(ramDraft, serverDraft)}
                      onTouchEnd={() => persistProfile(ramDraft, serverDraft)}
                      onKeyUp={() => persistProfile(ramDraft, serverDraft)}
                      className="flex-1"
                    />
                    <span className="font-mono text-xs font-semibold text-emerald-400 shrink-0 w-14 text-right tabular-nums">
                      {(ramDraft / 1024).toFixed(1)} ГБ
                    </span>
                  </div>
                </div>
              </div>
            </div>

            {/* Compact Collapsible Console Drawer */}
            <div className="shrink-0 border-t border-white/[0.08] bg-[#0B0E14]/95">
              <div className="flex items-center justify-between gap-3 px-6 h-9">
                <button
                  type="button"
                  onClick={() => setShowConsole((s) => !s)}
                  className="flex items-center gap-2.5 min-w-0 flex-1 text-left group"
                >
                  <TerminalWindow
                    size={14}
                    className={
                      isThisRunning ? "text-emerald-400 shrink-0" : "text-zinc-500 shrink-0"
                    }
                  />
                  <span className="text-[11px] font-medium text-zinc-400 group-hover:text-zinc-200 shrink-0">
                    Логи
                  </span>
                  {latestLog && !showConsole && (
                    <span
                      className={`text-[11px] font-mono truncate ${
                        latestLog.stream === "stderr"
                          ? "text-red-400/90"
                          : latestLog.stream === "system"
                            ? "text-emerald-400/90"
                            : "text-zinc-500"
                      }`}
                    >
                      {latestLog.line}
                    </span>
                  )}
                </button>

                <div className="flex items-center gap-3 shrink-0">
                  {logs.length > 0 && showConsole && (
                    <button
                      type="button"
                      onClick={onClearLogs}
                      className="text-[11px] text-zinc-500 hover:text-zinc-200"
                    >
                      Очистить
                    </button>
                  )}
                  <button
                    type="button"
                    onClick={() => setShowConsole((s) => !s)}
                    className="p-1 text-zinc-500 hover:text-white"
                    aria-label={showConsole ? "Свернуть логи" : "Развернуть логи"}
                  >
                    {showConsole ? <CaretDown size={13} /> : <CaretUp size={13} />}
                  </button>
                </div>
              </div>

              <AnimatePresence initial={false}>
                {showConsole && (
                  <motion.div
                    initial={{ height: 0, opacity: 0 }}
                    animate={{ height: 200, opacity: 1 }}
                    exit={{ height: 0, opacity: 0 }}
                    transition={{ type: "spring", stiffness: 260, damping: 28 }}
                    className="overflow-hidden border-t border-white/[0.06]"
                  >
                    <div className="h-[200px] overflow-y-auto px-6 py-3 font-mono text-[11.5px] leading-relaxed bg-[#080A0E]">
                      {logs.length === 0 ? (
                        <div className="h-full flex items-center justify-center text-zinc-600 text-xs">
                          Логи появятся после нажатия «Играть».
                        </div>
                      ) : (
                        logs.map((entry, idx) => (
                          <div
                            key={idx}
                            className={`whitespace-pre-wrap break-all ${
                              entry.stream === "stderr"
                                ? "text-red-400/90"
                                : entry.stream === "system"
                                  ? "text-emerald-400"
                                  : "text-zinc-300"
                            }`}
                          >
                            {entry.line}
                          </div>
                        ))
                      )}
                      <div ref={logEndRef} />
                    </div>
                  </motion.div>
                )}
              </AnimatePresence>
            </div>
          </>
        )}
      </section>
    </div>
  );
};
