import React, { useEffect, useMemo, useRef, useState } from "react";
import { AnimatePresence, motion } from "framer-motion";
import {
  User,
  GlobeHemisphereWest,
  Play,
  ArrowRight,
  ArrowLeft,
  X,
  CheckCircle,
  WarningCircle,
  Sparkle,
  UploadSimple,
  TShirt,
} from "@phosphor-icons/react";
import { api, formatLoaderLabel } from "../lib/api";
import {
  DEFAULT_SKINS,
  getDefaultSkinDataUrl,
  readUploadedSkinPng,
} from "../lib/skins";
import type {
  Account,
  AppConfig,
  ModLoader,
  OfficialSkin,
  Profile,
  ServerQueryResult,
} from "../lib/types";
import { PixelAvatar } from "./PixelAvatar";
import { SkinCharacterCanvas } from "./SkinCharacterCanvas";
import { LoaderCrest } from "./LoaderCrest";

interface QuickStartTutorialProps {
  config: AppConfig;
  activeAccount: Account | null;
  activeSkinUrl: string | null;
  activeProfile: Profile | null;
  onConfigChange: (cfg: AppConfig) => void;
  onSkinUpdated: (skinUrl: string) => void;
  onClose: () => void;
  onConnectAndPlay: (profileId: string) => void;
}

const DEFAULT_SERVER_ADDRESS = "92.6.89.48";

const OFFICIAL_SKIN_IDS = new Set([
  "steve",
  "alex",
  "ari",
  "efe",
  "kai",
  "makena",
  "noor",
  "sunny",
  "zuri",
  "custom",
]);

const STEPS = [
  { id: 0, title: "Никнейм" },
  { id: 1, title: "Скин" },
  { id: 2, title: "Сервер" },
  { id: 3, title: "Вход" },
];

let cachedOfficialSkins: OfficialSkin[] | null = null;

export const QuickStartTutorial: React.FC<QuickStartTutorialProps> = ({
  config,
  activeAccount,
  activeSkinUrl,
  activeProfile,
  onConfigChange,
  onSkinUpdated,
  onClose,
  onConnectAndPlay,
}) => {
  const [step, setStep] = useState(0);
  const [username, setUsername] = useState(
    activeAccount?.username && activeAccount.username !== "Player"
      ? activeAccount.username
      : ""
  );
  const [selectedSkinId, setSelectedSkinId] = useState<string>(() => {
    const cur = activeAccount?.skinId ?? "steve";
    return OFFICIAL_SKIN_IDS.has(cur) ? cur : "steve";
  });
  const [customSkinDataUrl, setCustomSkinDataUrl] = useState<string | null>(
    activeAccount?.skinId === "custom" ? activeSkinUrl : null
  );
  const [customSkinName, setCustomSkinName] = useState<string | null>(null);
  const [officialSkins, setOfficialSkins] = useState<OfficialSkin[]>(
    () => cachedOfficialSkins ?? []
  );

  useEffect(() => {
    if (cachedOfficialSkins) return;
    let active = true;
    api
      .getOfficialDefaultSkins()
      .then((list) => {
        if (!active || list.length === 0) return;
        cachedOfficialSkins = list;
        setOfficialSkins(list);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const [serverAddr, setServerAddr] = useState(
    activeProfile?.serverAddress?.trim() || DEFAULT_SERVER_ADDRESS
  );
  const [detectingServer, setDetectingServer] = useState(false);
  const [detectedServer, setDetectedServer] = useState<ServerQueryResult | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const fileInputRef = useRef<HTMLInputElement | null>(null);

  const parseDetectedLoader = (raw: string | null | undefined): ModLoader | null => {
    if (!raw) return null;
    const l = raw.toLowerCase();
    if (l === "neoforge" || l === "forge" || l === "fabric" || l === "vanilla") {
      return l;
    }
    return null;
  };

  const detectServerInfo = async (addrRaw: string): Promise<ServerQueryResult | null> => {
    const clean = addrRaw.trim();
    if (!clean || !activeProfile) {
      setDetectedServer(null);
      return null;
    }
    setDetectingServer(true);
    try {
      const res = await api.queryMinecraftServer(activeProfile.id, clean);
      setDetectedServer(res);
      return res;
    } catch {
      setDetectedServer(null);
      return null;
    } finally {
      setDetectingServer(false);
    }
  };

  const handleNextFromStep2 = async () => {
    setError(null);
    if (serverAddr.trim() && detectedServer?.address !== serverAddr.trim()) {
      await detectServerInfo(serverAddr);
    }
    setStep(3);
  };

  const skinOptions = useMemo(() => {
    if (officialSkins.length > 0) {
      return officialSkins.map((s) => ({
        id: s.id,
        name: s.name,
        dataUrl: s.dataUrl,
      }));
    }
    return DEFAULT_SKINS.map((s) => ({
      id: s.id,
      name: s.name,
      dataUrl: getDefaultSkinDataUrl(s.id),
    }));
  }, [officialSkins]);

  const currentSkinDataUrl =
    selectedSkinId === "custom" && customSkinDataUrl
      ? customSkinDataUrl
      : skinOptions.find((s) => s.id === selectedSkinId)?.dataUrl ??
        skinOptions[0]?.dataUrl ??
        "";

  const currentSkinLabel =
    selectedSkinId === "custom"
      ? customSkinName ?? "Свой скин (.png)"
      : skinOptions.find((s) => s.id === selectedSkinId)?.name ?? "Стив";

  const validateUsername = (raw: string): string | null => {
    const clean = raw.trim();
    if (clean.length < 3 || clean.length > 16) {
      return "Ник должен быть от 3 до 16 символов.";
    }
    if (!/^[a-zA-Z0-9_]+$/.test(clean)) {
      return "Используй только латинские буквы, цифры и знак подчёркивания (_).";
    }
    return null;
  };

  const handleNextFromStep0 = () => {
    const err = validateUsername(username);
    if (err) {
      setError(err);
      return;
    }
    setError(null);
    setStep(1);
  };

  const handleUploadFile = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    setError(null);
    try {
      const dataUrl = await readUploadedSkinPng(file);
      setCustomSkinDataUrl(dataUrl);
      setCustomSkinName(file.name);
      setSelectedSkinId("custom");
    } catch (err) {
      setError(String(err));
    }
  };

  const applyAndFinish = async (launchImmediately: boolean) => {
    const err = validateUsername(username);
    if (err) {
      setError(err);
      setStep(0);
      return;
    }
    setError(null);
    setBusy(true);
    try {
      const cleanName = username.trim();
      let nextCfg = config;

      // 1. Activate existing account or create new offline account
      let targetAccount = nextCfg.accounts.find(
        (a) => a.username.toLowerCase() === cleanName.toLowerCase()
      );
      if (targetAccount) {
        if (nextCfg.activeAccountId !== targetAccount.id) {
          nextCfg = await api.setActiveAccount(targetAccount.id);
        }
      } else {
        nextCfg = await api.addAccount(cleanName);
        targetAccount = nextCfg.accounts.find((a) => a.id === nextCfg.activeAccountId);
      }

      // 2. Persist selected or uploaded 64x64 PNG skin to account
      if (targetAccount && currentSkinDataUrl) {
        nextCfg = await api.setAccountSkin(
          targetAccount.id,
          selectedSkinId,
          currentSkinDataUrl
        );
        onSkinUpdated(currentSkinDataUrl);
      }

      // 3. Auto-prepare matching MC version + loader profile for the server!
      const cleanAddr = serverAddr.trim();
      const detectedLoader = parseDetectedLoader(detectedServer?.detectedLoader);
      const detectedVersion = detectedServer?.detectedMcVersion ?? null;

      let targetProfileId = activeProfile?.id ?? nextCfg.activeProfileId ?? null;
      if (cleanAddr && (detectedLoader || detectedVersion)) {
        nextCfg = await api.prepareProfileForServer({
          serverAddress: cleanAddr,
          mcVersion: detectedVersion,
          loader: detectedLoader,
        });
        targetProfileId = nextCfg.activeProfileId;
      } else {
        const targetProfile =
          nextCfg.profiles.find((p) => p.id === targetProfileId) ??
          nextCfg.profiles[0] ??
          null;
        if (targetProfile) {
          nextCfg = await api.updateProfile({
            ...targetProfile,
            serverAddress: cleanAddr || null,
            autoConnect: Boolean(cleanAddr),
            autoSyncFromServer: Boolean(cleanAddr),
          });
          targetProfileId = targetProfile.id;
        }
      }

      onConfigChange(nextCfg);
      try {
        localStorage.setItem("kraft_onboarding_v2", "1");
      } catch {
        // ignore storage errors
      }
      onClose();

      if (launchImmediately && targetProfileId) {
        onConnectAndPlay(targetProfileId);
      }
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  };

  const handleDismiss = () => {
    try {
      localStorage.setItem("kraft_onboarding_v2", "1");
    } catch {
      // ignore storage errors
    }
    onClose();
  };

  const previewName = username.trim() || activeAccount?.username || "Player";

  return (
    <div
      className="fixed inset-0 z-40 flex items-center justify-center bg-black/72 backdrop-blur-md p-4"
      onClick={handleDismiss}
    >
      <motion.div
        initial={{ opacity: 0, scale: 0.95, y: 12 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.95, y: 12 }}
        transition={{ type: "spring", stiffness: 260, damping: 24 }}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl rounded-2xl glass-panel overflow-hidden"
      >
        {/* Top Header + 4-Step Progress */}
        <div className="px-6 pt-5 pb-4 border-b border-white/[0.08] bg-white/[0.02]">
          <div className="flex items-center justify-between gap-3">
            <div className="flex items-center gap-2.5">
              <div className="h-8 w-8 rounded-xl bg-emerald-500/18 border border-emerald-400/35 flex items-center justify-center text-emerald-300">
                <Sparkle size={16} weight="duotone" />
              </div>
              <div>
                <h2 className="text-sm font-bold text-white leading-none">
                  Быстрый старт
                </h2>
                <p className="text-[11px] text-zinc-400 mt-1">
                  Ник, скин, адрес сервера — и сразу в игру
                </p>
              </div>
            </div>

            <button
              type="button"
              onClick={handleDismiss}
              className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-white/[0.07] transition-colors"
              aria-label="Закрыть"
            >
              <X size={17} />
            </button>
          </div>

          {/* 4-Step Indicator Bar */}
          <div className="mt-4 grid grid-cols-4 gap-2">
            {STEPS.map((s) => {
              const active = step === s.id;
              const done = step > s.id;
              return (
                <button
                  key={s.id}
                  type="button"
                  onClick={() => {
                    if (s.id < step) {
                      setError(null);
                      setStep(s.id);
                    }
                  }}
                  className="text-left"
                >
                  <div
                    className={`h-1.5 rounded-full transition-all duration-300 ${
                      done
                        ? "bg-emerald-400"
                        : active
                          ? "bg-emerald-500"
                          : "bg-white/[0.08]"
                    }`}
                  />
                  <div className="flex items-center gap-1.5 mt-1.5">
                    <span
                      className={`text-[10px] font-mono font-semibold ${
                        active || done ? "text-emerald-300" : "text-zinc-500"
                      }`}
                    >
                      0{s.id + 1}
                    </span>
                    <span
                      className={`text-[11px] font-medium truncate ${
                        active ? "text-white" : done ? "text-zinc-300" : "text-zinc-500"
                      }`}
                    >
                      {s.title}
                    </span>
                  </div>
                </button>
              );
            })}
          </div>
        </div>

        {error && (
          <div className="mx-6 mt-4 flex items-start gap-2 rounded-xl border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-200">
            <WarningCircle size={15} className="text-red-400 shrink-0 mt-0.5" />
            <span>{error}</span>
          </div>
        )}

        {/* Hidden PNG file picker for custom skins */}
        <input
          ref={fileInputRef}
          type="file"
          accept="image/png,.png"
          onChange={handleUploadFile}
          className="hidden"
        />

        {/* Step Body */}
        <div className="p-6 min-h-[280px] flex flex-col justify-between">
          <AnimatePresence mode="wait">
            {step === 0 && (
              <motion.div
                key="step-0"
                initial={{ opacity: 0, x: 14 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: -14 }}
                transition={{ duration: 0.16 }}
                className="space-y-5"
              >
                <div className="flex items-center gap-4">
                  <div className="rounded-xl overflow-hidden ring-1 ring-emerald-400/30 shrink-0 shadow-lg">
                    <PixelAvatar
                      username={previewName}
                      skinDataUrl={currentSkinDataUrl}
                      size={56}
                    />
                  </div>
                  <div>
                    <h3 className="text-lg font-bold text-white leading-snug">
                      Шаг 1. Поставь свой ник
                    </h3>
                    <p className="text-xs text-zinc-400 mt-1">
                      Под этим именем тебя увидят игроки на сервере.
                    </p>
                  </div>
                </div>

                <div className="relative">
                  <User
                    size={16}
                    className="absolute left-3.5 top-1/2 -translate-y-1/2 text-emerald-400"
                  />
                  <input
                    type="text"
                    autoFocus
                    value={username}
                    onChange={(e) => {
                      setUsername(e.target.value);
                      if (error) setError(null);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") handleNextFromStep0();
                    }}
                    placeholder="Например: Steve_2026"
                    className="w-full rounded-xl border border-white/[0.12] bg-[#090B0F] pl-10 pr-4 py-3 text-sm font-mono text-white placeholder:text-zinc-600 focus:border-emerald-500/70 focus:outline-none"
                  />
                </div>

                <div className="flex items-center justify-between pt-3">
                  <button
                    type="button"
                    onClick={handleDismiss}
                    className="text-xs text-zinc-500 hover:text-zinc-300 transition-colors"
                  >
                    Пропустить
                  </button>
                  <button
                    type="button"
                    onClick={handleNextFromStep0}
                    className="flex items-center gap-2 rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-5 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 active:scale-[0.98] transition-all"
                  >
                    Далее
                    <ArrowRight size={14} weight="bold" />
                  </button>
                </div>
              </motion.div>
            )}

            {step === 1 && (
              <motion.div
                key="step-1"
                initial={{ opacity: 0, x: 14 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: -14 }}
                transition={{ duration: 0.16 }}
                className="space-y-4"
              >
                <div className="flex items-center justify-between gap-3">
                  <div>
                    <h3 className="text-lg font-bold text-white leading-snug">
                      Шаг 2. Выбери скин
                    </h3>
                    <p className="text-xs text-zinc-400 mt-0.5">
                      Возьми один из готовых или загрузи свой PNG (64×64 / 64×32).
                    </p>
                  </div>
                  <button
                    type="button"
                    onClick={() => fileInputRef.current?.click()}
                    className="flex items-center gap-1.5 rounded-xl border border-emerald-500/35 bg-emerald-500/12 px-3.5 py-2 text-xs font-semibold text-emerald-300 hover:bg-emerald-500/22 active:scale-[0.98] transition-all shrink-0"
                  >
                    <UploadSimple size={14} weight="bold" />
                    Загрузить .png
                  </button>
                </div>

                {/* Asymmetric Preview Stage + Default Skins Grid */}
                <div className="grid grid-cols-1 sm:grid-cols-[155px_1fr] gap-4 items-stretch">
                  {/* Live Full-Body Character Pedestal */}
                  <div className="relative rounded-xl border border-white/[0.09] bg-gradient-to-b from-[#131924] to-[#0A0D13] p-4 flex flex-col items-center justify-center overflow-hidden">
                    <div
                      className="pointer-events-none absolute bottom-3 h-8 w-24 rounded-full bg-emerald-500/20 blur-xl"
                      aria-hidden="true"
                    />
                    <SkinCharacterCanvas
                      skinDataUrl={currentSkinDataUrl}
                      height={144}
                      className="relative z-10 drop-shadow-[0_8px_16px_rgba(0,0,0,0.65)]"
                    />
                    <div className="relative z-10 mt-3 text-center max-w-full">
                      <div className="text-xs font-semibold text-white truncate">
                        {currentSkinLabel}
                      </div>
                      <div className="text-[10px] font-mono text-emerald-400/90 mt-0.5">
                        {selectedSkinId === "custom" ? "Пользовательский" : "Готовый скин"}
                      </div>
                    </div>
                  </div>

                  {/* Official Minecraft Default Skins Grid (3x3) */}
                  <div className="grid grid-cols-3 gap-2">
                    {skinOptions.map((preset) => {
                      const active = selectedSkinId === preset.id;
                      return (
                        <button
                          key={preset.id}
                          type="button"
                          onClick={() => {
                            setSelectedSkinId(preset.id);
                            setError(null);
                          }}
                          className={`flex items-center gap-2 rounded-xl border px-2.5 py-2 text-left transition-all active:scale-[0.97] ${
                            active
                              ? "border-emerald-500/65 bg-emerald-500/14 text-white shadow-[inset_0_1px_0_rgba(255,255,255,0.1)]"
                              : "border-white/[0.08] bg-[#0B0E14] text-zinc-300 hover:border-white/20 hover:bg-white/[0.03]"
                          }`}
                        >
                          <PixelAvatar
                            username={preset.name}
                            skinDataUrl={preset.dataUrl}
                            size={28}
                          />
                          <span className="text-xs font-semibold truncate flex-1">
                            {preset.name}
                          </span>
                          {active && (
                            <CheckCircle
                              size={13}
                              weight="fill"
                              className="text-emerald-400 shrink-0"
                            />
                          )}
                        </button>
                      );
                    })}
                  </div>
                </div>

                <div className="flex items-center justify-between pt-2">
                  <button
                    type="button"
                    onClick={() => setStep(0)}
                    className="flex items-center gap-1.5 text-xs text-zinc-400 hover:text-zinc-100 transition-colors"
                  >
                    <ArrowLeft size={13} />
                    Назад
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setError(null);
                      setStep(2);
                    }}
                    className="flex items-center gap-2 rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-5 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 active:scale-[0.98] transition-all"
                  >
                    Далее
                    <ArrowRight size={14} weight="bold" />
                  </button>
                </div>
              </motion.div>
            )}

            {step === 2 && (
              <motion.div
                key="step-2"
                initial={{ opacity: 0, x: 14 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: -14 }}
                transition={{ duration: 0.16 }}
                className="space-y-5"
              >
                <div>
                  <h3 className="text-lg font-bold text-white leading-snug">
                    Шаг 3. Впиши адрес сервера
                  </h3>
                  <p className="text-xs text-zinc-400 mt-1 leading-relaxed">
                    Лаунчер сам опросит сервер, докачает нужные моды, проверит Java и подключит тебя сразу после запуска.
                  </p>
                </div>

                <div className="relative">
                  <GlobeHemisphereWest
                    size={16}
                    className="absolute left-3.5 top-1/2 -translate-y-1/2 text-emerald-400"
                  />
                  <input
                    type="text"
                    autoFocus
                    value={serverAddr}
                    onChange={(e) => {
                      setServerAddr(e.target.value);
                      if (detectedServer && detectedServer.address !== e.target.value.trim()) {
                        setDetectedServer(null);
                      }
                    }}
                    onBlur={() => {
                      if (serverAddr.trim() && detectedServer?.address !== serverAddr.trim()) {
                        detectServerInfo(serverAddr);
                      }
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter") {
                        handleNextFromStep2();
                      }
                    }}
                    placeholder="92.6.89.48"
                    className="w-full rounded-xl border border-white/[0.12] bg-[#090B0F] pl-10 pr-4 py-3 text-sm font-mono text-white placeholder:text-zinc-600 focus:border-emerald-500/70 focus:outline-none"
                  />
                </div>

                {detectingServer ? (
                  <div className="rounded-xl border border-white/[0.08] bg-[#090B0F]/80 px-3.5 py-2.5 text-xs text-zinc-300 animate-pulse">
                    Определяю версию Minecraft и загрузчик сервера...
                  </div>
                ) : detectedServer ? (
                  <div
                    className={`rounded-xl border px-3.5 py-2.5 text-xs flex items-center justify-between gap-3 ${
                      detectedServer.online
                        ? "border-emerald-500/30 bg-emerald-500/10 text-emerald-200"
                        : "border-amber-500/25 bg-amber-500/10 text-amber-200"
                    }`}
                  >
                    <div className="flex items-center gap-2 min-w-0">
                      {parseDetectedLoader(detectedServer.detectedLoader) && (
                        <LoaderCrest
                          loader={parseDetectedLoader(detectedServer.detectedLoader)!}
                          size={16}
                        />
                      )}
                      <span className="truncate">
                        {detectedServer.online
                          ? `Обнаружен сервер: ${
                              parseDetectedLoader(detectedServer.detectedLoader)
                                ? formatLoaderLabel(
                                    parseDetectedLoader(detectedServer.detectedLoader)!
                                  )
                                : "Minecraft"
                            } ${detectedServer.detectedMcVersion ?? detectedServer.versionName}${
                              detectedServer.mods.length > 0
                                ? ` · ${detectedServer.mods.length} модов`
                                : ""
                            }`
                          : "Сервер сейчас оффлайн — загрузчик проверится автоматически перед запуском игры."}
                      </span>
                    </div>
                  </div>
                ) : (
                  <p className="text-[11px] text-zinc-500">
                    Лаунчер сам определит загрузчик сервера (NeoForge / Fabric / Forge) и настроит нужную версию Minecraft.
                  </p>
                )}

                <div className="flex items-center justify-between pt-2">
                  <button
                    type="button"
                    onClick={() => setStep(1)}
                    className="flex items-center gap-1.5 text-xs text-zinc-400 hover:text-zinc-100 transition-colors"
                  >
                    <ArrowLeft size={13} />
                    Назад
                  </button>
                  <button
                    type="button"
                    disabled={detectingServer}
                    onClick={handleNextFromStep2}
                    className="flex items-center gap-2 rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-5 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 disabled:opacity-50 active:scale-[0.98] transition-all"
                  >
                    {detectingServer ? "Проверка..." : "Далее"}
                    <ArrowRight size={14} weight="bold" />
                  </button>
                </div>
              </motion.div>
            )}

            {step === 3 && (
              <motion.div
                key="step-3"
                initial={{ opacity: 0, x: 14 }}
                animate={{ opacity: 1, x: 0 }}
                exit={{ opacity: 0, x: -14 }}
                transition={{ duration: 0.16 }}
                className="space-y-5"
              >
                <div>
                  <h3 className="text-lg font-bold text-white leading-snug">
                    Шаг 4. Всё готово к подключению
                  </h3>
                  <p className="text-xs text-zinc-400 mt-1">
                    Нажми кнопку ниже — лаунчер сохранит настройки и сразу запустит игру.
                  </p>
                </div>

                {/* Summary Card with full-body skin preview */}
                <div className="rounded-xl border border-white/[0.08] bg-[#090B0F]/85 p-4 flex items-center gap-5">
                  <div className="rounded-xl border border-white/[0.07] bg-[#0E131B] px-4 py-3 flex items-center justify-center shrink-0">
                    <SkinCharacterCanvas skinDataUrl={currentSkinDataUrl} height={96} />
                  </div>

                  <div className="flex-1 min-w-0 space-y-2.5">
                    <div className="flex items-center justify-between gap-2">
                      <div className="min-w-0">
                        <div className="text-[10px] uppercase tracking-wider text-zinc-500">
                          Игрок
                        </div>
                        <div className="text-sm font-bold text-white font-mono truncate">
                          {previewName}
                        </div>
                      </div>
                      <span className="inline-flex items-center gap-1 rounded-md bg-emerald-500/12 border border-emerald-500/25 px-2 py-0.5 text-[10px] text-emerald-300 shrink-0">
                        <TShirt size={11} />
                        {currentSkinLabel}
                      </span>
                    </div>

                    <div className="h-px bg-white/[0.06]" />

                    <div className="flex items-center justify-between gap-2">
                      <div className="flex items-center gap-2 min-w-0">
                        <LoaderCrest
                          loader={
                            parseDetectedLoader(detectedServer?.detectedLoader) ??
                            activeProfile?.loader ??
                            "vanilla"
                          }
                          size={16}
                        />
                        <div className="min-w-0">
                          <div className="text-[10px] uppercase tracking-wider text-zinc-500">
                            {serverAddr.trim() ? "Сервер" : "Режим"}
                          </div>
                          <div className="text-xs font-mono font-semibold text-emerald-300 truncate">
                            {serverAddr.trim() || "Одиночная игра"}
                          </div>
                        </div>
                      </div>
                      <span className="rounded-md bg-white/[0.06] px-2 py-0.5 text-[10px] font-mono text-zinc-300 shrink-0">
                        {detectedServer?.detectedMcVersion ?? activeProfile?.mcVersion ?? "26.4.1"}{" "}
                        ·{" "}
                        {formatLoaderLabel(
                          parseDetectedLoader(detectedServer?.detectedLoader) ??
                            activeProfile?.loader ??
                            "vanilla"
                        )}
                      </span>
                    </div>
                  </div>
                </div>

                <div className="flex items-center justify-between gap-3 pt-1">
                  <button
                    type="button"
                    disabled={busy}
                    onClick={() => setStep(2)}
                    className="flex items-center gap-1.5 text-xs text-zinc-400 hover:text-zinc-100 transition-colors"
                  >
                    <ArrowLeft size={13} />
                    Назад
                  </button>

                  <div className="flex items-center gap-2.5">
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => applyAndFinish(false)}
                      className="rounded-xl border border-white/12 bg-white/[0.04] px-4 py-2.5 text-xs font-medium text-zinc-200 hover:bg-white/[0.08] transition-colors"
                    >
                      Сохранить
                    </button>
                    <button
                      type="button"
                      disabled={busy}
                      onClick={() => applyAndFinish(true)}
                      className="flex items-center gap-2 rounded-xl bg-gradient-to-b from-emerald-400 via-emerald-500 to-emerald-600 px-6 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-500 disabled:opacity-50 active:scale-[0.98] transition-all shadow-[inset_0_1px_0_rgba(255,255,255,0.4),0_10px_28px_-6px_rgba(16,185,129,0.6)]"
                    >
                      <Play size={14} weight="fill" />
                      {busy
                        ? "Запуск..."
                        : serverAddr.trim()
                          ? "Подключиться и играть"
                          : "Играть"}
                    </button>
                  </div>
                </div>
              </motion.div>
            )}
          </AnimatePresence>
        </div>
      </motion.div>
    </div>
  );
};
