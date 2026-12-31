import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  UserPlus,
  Trash,
  CheckCircle,
  DownloadSimple,
  Coffee,
  FolderOpen,
  WarningCircle,
  SlidersHorizontal,
  TShirt,
  UploadSimple,
  ArrowsClockwise,
} from "@phosphor-icons/react";
import { api } from "../lib/api";
import { DEFAULT_SKINS, getDefaultSkinDataUrl, readUploadedSkinPng } from "../lib/skins";
import type {
  AppConfig,
  JavaInstallation,
  LauncherUpdateInfo,
  OfficialSkin,
  UpdateProgressEvent,
} from "../lib/types";
import { PixelAvatar } from "./PixelAvatar";
import { SkinCharacterCanvas } from "./SkinCharacterCanvas";
import { SpotlightCard } from "./SpotlightCard";

interface SettingsViewProps {
  config: AppConfig;
  activeSkinUrl: string | null;
  launcherVersion: string;
  availableUpdate: LauncherUpdateInfo | null;
  updatingApp: boolean;
  updateProgress: UpdateProgressEvent | null;
  onUpdateFound: (info: LauncherUpdateInfo) => void;
  onInstallUpdate: (info: LauncherUpdateInfo) => void;
  onConfigChange: (cfg: AppConfig) => void;
  onSkinUpdated: (skinUrl: string) => void;
}

const JAVA_VERSIONS = [8, 17, 21, 25];

export const SettingsView: React.FC<SettingsViewProps> = ({
  config,
  activeSkinUrl,
  launcherVersion,
  availableUpdate,
  updatingApp,
  updateProgress,
  onUpdateFound,
  onInstallUpdate,
  onConfigChange,
  onSkinUpdated,
}) => {
  const [newUsername, setNewUsername] = useState("");
  const [javas, setJavas] = useState<JavaInstallation[]>([]);
  const [loadingJava, setLoadingJava] = useState(true);
  const [installingMajor, setInstallingMajor] = useState<number | null>(null);
  const [officialSkins, setOfficialSkins] = useState<OfficialSkin[]>([]);
  const [savingSkin, setSavingSkin] = useState(false);
  const skinFileRef = useRef<HTMLInputElement | null>(null);

  const [defaultRam, setDefaultRam] = useState(config.settings.defaultRamMb);
  const [autoJava, setAutoJava] = useState(config.settings.autoInstallJava);
  const [turboMode, setTurboMode] = useState(config.settings.turboMode ?? true);
  const [mcRoot, setMcRoot] = useState(config.settings.minecraftRoot);
  const [updateRepo, setUpdateRepo] = useState(config.settings.updateRepo ?? "");
  const [autoCheckUpdates, setAutoCheckUpdates] = useState(
    config.settings.autoCheckUpdates ?? true
  );
  const [checkingUpdate, setCheckingUpdate] = useState(false);
  const [lastCheckResult, setLastCheckResult] = useState<LauncherUpdateInfo | null>(
    availableUpdate
  );
  const [notice, setNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const activeAccount =
    config.accounts.find((a) => a.id === config.activeAccountId) ?? config.accounts[0] ?? null;

  useEffect(() => {
    let active = true;
    api
      .getOfficialDefaultSkins()
      .then((list) => {
        if (active && list.length > 0) setOfficialSkins(list);
      })
      .catch(() => {});
    return () => {
      active = false;
    };
  }, []);

  const skinOptions = useMemo(() => {
    if (officialSkins.length > 0) {
      return officialSkins.map((s) => ({ id: s.id, name: s.name, dataUrl: s.dataUrl }));
    }
    return DEFAULT_SKINS.slice(0, 2).map((s) => ({
      id: s.id,
      name: s.name,
      dataUrl: getDefaultSkinDataUrl(s.id),
    }));
  }, [officialSkins]);

  const handleSelectSkin = async (skinId: string, dataUrl: string, label: string) => {
    if (!activeAccount || !dataUrl) return;
    setError(null);
    setNotice(null);
    setSavingSkin(true);
    try {
      const cfg = await api.setAccountSkin(activeAccount.id, skinId, dataUrl);
      onConfigChange(cfg);
      onSkinUpdated(dataUrl);
      setNotice(`Скин обновлён: ${label}`);
    } catch (err) {
      setError(String(err));
    } finally {
      setSavingSkin(false);
    }
  };

  const handleUploadSkin = async (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file || !activeAccount) return;
    setError(null);
    try {
      const dataUrl = await readUploadedSkinPng(file);
      await handleSelectSkin("custom", dataUrl, file.name);
    } catch (err) {
      setError(String(err));
    }
  };

  const refreshJava = async () => {
    setLoadingJava(true);
    try {
      const list = await api.listJavaInstallations();
      setJavas(list);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoadingJava(false);
    }
  };

  useEffect(() => {
    refreshJava();
  }, []);

  const handleAddAccount = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setNotice(null);
    try {
      const cfg = await api.addAccount(newUsername);
      onConfigChange(cfg);
      setNewUsername("");
    } catch (err) {
      setError(String(err));
    }
  };

  const handleInstallJava = async (major: number) => {
    setInstallingMajor(major);
    setError(null);
    setNotice(null);
    try {
      const info = await api.installJava(major);
      setNotice(`Java ${info.major} установлена: ${info.path}`);
      await refreshJava();
    } catch (err) {
      setError(String(err));
    } finally {
      setInstallingMajor(null);
    }
  };

  const handleSaveGlobal = async () => {
    setError(null);
    try {
      const cfg = await api.saveSettings({
        ...config.settings,
        defaultRamMb: defaultRam,
        autoInstallJava: autoJava,
        turboMode,
        minecraftRoot: mcRoot.trim() || config.settings.minecraftRoot,
        updateRepo: updateRepo.trim() || null,
        autoCheckUpdates,
      });
      onConfigChange(cfg);
      setNotice("Общие настройки сохранены.");
    } catch (err) {
      setError(String(err));
    }
  };

  const handleCheckUpdates = async () => {
    setError(null);
    setNotice(null);
    setCheckingUpdate(true);
    try {
      const cleanSource = updateRepo.trim();
      if (cleanSource !== (config.settings.updateRepo ?? "")) {
        const cfg = await api.saveSettings({
          ...config.settings,
          defaultRamMb: defaultRam,
          autoInstallJava: autoJava,
          turboMode,
          minecraftRoot: mcRoot.trim() || config.settings.minecraftRoot,
          updateRepo: cleanSource || null,
          autoCheckUpdates,
        });
        onConfigChange(cfg);
      }
      const info = await api.checkLauncherUpdate(cleanSource || null);
      setLastCheckResult(info);
      if (info.updateAvailable) {
        onUpdateFound(info);
        setNotice(`Найдено обновление: v${info.latestVersion}`);
      } else {
        setNotice(`У тебя актуальная версия Kraft Launcher v${info.currentVersion}.`);
      }
    } catch (err) {
      setError(String(err));
    } finally {
      setCheckingUpdate(false);
    }
  };

  return (
    <div className="h-full overflow-y-auto px-7 py-6 space-y-7 bg-[#090B0F]">
      <div className="border-b border-white/[0.08] pb-5">
        <h1 className="text-xl font-bold tracking-tight text-white">
          Аккаунты, Java и настройки
        </h1>
        <p className="text-xs text-zinc-400 mt-1">
          Управление оффлайн-профилями игроков, средами исполнения Java (8 / 17 / 21 / 25) и папками данных.
        </p>
      </div>

      {error && (
        <div className="flex items-center gap-2 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-2.5 text-xs text-red-200">
          <WarningCircle size={15} className="text-red-400 shrink-0" />
          <span>{error}</span>
        </div>
      )}

      {notice && (
        <div className="flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-200">
          <CheckCircle size={15} className="text-emerald-400 shrink-0" />
          <span className="font-mono break-all">{notice}</span>
        </div>
      )}

      {/* Section 1: Offline Accounts */}
      <SpotlightCard className="p-5 space-y-4">
        <div className="flex items-center justify-between border-b border-white/[0.07] pb-3">
          <h2 className="text-sm font-semibold text-zinc-100">Оффлайн-аккаунты</h2>
          <span className="rounded-md bg-white/[0.04] border border-white/[0.07] px-2 py-0.5 text-[10px] font-mono text-zinc-400">
            OfflinePlayer UUIDv3
          </span>
        </div>

        <form onSubmit={handleAddAccount} className="flex flex-wrap gap-2.5 max-w-lg">
          <input
            type="text"
            value={newUsername}
            onChange={(e) => setNewUsername(e.target.value)}
            placeholder="Никнейм (3–16 символов, латиница/цифры/_)"
            className="flex-1 min-w-[220px] rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500/60 focus:outline-none"
          />
          <button
            type="submit"
            className="flex items-center gap-1.5 rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-4 py-2 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 active:scale-[0.98] transition-all"
          >
            <UserPlus size={15} weight="bold" />
            Добавить
          </button>
        </form>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
          {config.accounts.map((acc) => {
            const active = acc.id === config.activeAccountId;
            return (
              <div
                key={acc.id}
                onClick={async () => onConfigChange(await api.setActiveAccount(acc.id))}
                className={`flex items-center justify-between rounded-xl border px-4 py-3 cursor-pointer transition-all ${
                  active
                    ? "border-emerald-500/50 bg-emerald-500/12 shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]"
                    : "border-white/[0.08] bg-[#0B0E14] hover:border-white/20"
                }`}
              >
                <div className="flex items-center gap-3 min-w-0">
                  <div className="rounded-lg overflow-hidden ring-1 ring-white/15 shrink-0">
                    <PixelAvatar
                      username={acc.username}
                      skinDataUrl={active ? activeSkinUrl : null}
                      skinId={acc.skinId}
                      size={36}
                    />
                  </div>
                  <div className="min-w-0">
                    <div className="flex items-center gap-2">
                      <span className="text-sm font-semibold text-zinc-100 truncate">
                        {acc.username}
                      </span>
                      {active && (
                        <CheckCircle size={14} weight="fill" className="text-emerald-400 shrink-0" />
                      )}
                    </div>
                    <p className="text-[11px] font-mono text-zinc-500 truncate">{acc.uuid}</p>
                  </div>
                </div>
                {config.accounts.length > 1 && (
                  <button
                    type="button"
                    onClick={async (e) => {
                      e.stopPropagation();
                      try {
                        onConfigChange(await api.deleteAccount(acc.id));
                      } catch (err) {
                        setError(String(err));
                      }
                    }}
                    className="p-1.5 rounded-lg text-zinc-500 hover:text-red-400 hover:bg-red-500/10 transition-colors"
                  >
                    <Trash size={15} />
                  </button>
                )}
              </div>
            );
          })}
        </div>
        {/* Skin Selector for Active Account */}
        {activeAccount && (
          <div className="pt-4 border-t border-white/[0.07] space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="flex items-center gap-2">
                <TShirt size={16} weight="duotone" className="text-emerald-400" />
                <h3 className="text-xs font-semibold text-zinc-200">
                  Скин персонажа ({activeAccount.username})
                </h3>
              </div>
              <input
                ref={skinFileRef}
                type="file"
                accept="image/png,.png"
                onChange={handleUploadSkin}
                className="hidden"
              />
              <button
                type="button"
                disabled={savingSkin}
                onClick={() => skinFileRef.current?.click()}
                className="flex items-center gap-1.5 rounded-lg border border-emerald-500/35 bg-emerald-500/12 px-3 py-1.5 text-xs font-semibold text-emerald-300 hover:bg-emerald-500/20 active:scale-[0.98] transition-all disabled:opacity-50"
              >
                <UploadSimple size={13} weight="bold" />
                Загрузить свой .png
              </button>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-[150px_1fr] gap-4 items-stretch">
              <div className="rounded-xl border border-white/[0.08] bg-gradient-to-b from-[#131924] to-[#0A0D13] p-4 flex flex-col items-center justify-center">
                <SkinCharacterCanvas
                  skinDataUrl={activeSkinUrl ?? skinOptions[0]?.dataUrl ?? ""}
                  height={128}
                  className="drop-shadow-[0_8px_16px_rgba(0,0,0,0.65)]"
                />
                <div className="mt-2.5 text-[11px] font-mono text-emerald-400/90 truncate max-w-full">
                  {activeAccount.skinId === "custom"
                    ? "Свой .png"
                    : skinOptions.find((s) => s.id === activeAccount.skinId)?.name ?? "Стив"}
                </div>
              </div>

              <div className="grid grid-cols-2 sm:grid-cols-3 gap-2">
                {skinOptions.map((preset) => {
                  const selected = activeAccount.skinId === preset.id;
                  return (
                    <button
                      key={preset.id}
                      type="button"
                      disabled={savingSkin}
                      onClick={() => handleSelectSkin(preset.id, preset.dataUrl, preset.name)}
                      className={`flex items-center gap-2 rounded-xl border px-2.5 py-2 text-left transition-all active:scale-[0.97] ${
                        selected
                          ? "border-emerald-500/65 bg-emerald-500/14 text-white"
                          : "border-white/[0.08] bg-[#0B0E14] text-zinc-300 hover:border-white/20 hover:bg-white/[0.03]"
                      }`}
                    >
                      <PixelAvatar
                        username={preset.name}
                        skinDataUrl={preset.dataUrl}
                        size={28}
                      />
                      <span className="text-xs font-semibold truncate flex-1">{preset.name}</span>
                      {selected && (
                        <CheckCircle size={13} weight="fill" className="text-emerald-400 shrink-0" />
                      )}
                    </button>
                  );
                })}
              </div>
            </div>
          </div>
        )}
      </SpotlightCard>

      {/* Section 2: Java Runtimes */}
      <SpotlightCard className="p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.07] pb-3">
          <div className="flex items-center gap-2.5">
            <div className="h-7 w-7 rounded-lg bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
              <Coffee size={15} weight="duotone" />
            </div>
            <h2 className="text-sm font-semibold text-zinc-100">Среды Java (Adoptium Temurin)</h2>
          </div>
          <div className="flex flex-wrap gap-2">
            {JAVA_VERSIONS.map((major) => {
              const hasMajor = javas.some((j) => j.major === major);
              const busy = installingMajor === major;
              return (
                <button
                  key={major}
                  type="button"
                  disabled={installingMajor !== null}
                  onClick={() => handleInstallJava(major)}
                  className={`flex items-center gap-1.5 rounded-lg border px-2.5 py-1.5 text-xs font-mono font-medium transition-all active:scale-[0.97] ${
                    hasMajor
                      ? "border-emerald-500/35 bg-emerald-500/12 text-emerald-300"
                      : "border-white/10 bg-[#0B0E14] text-zinc-300 hover:border-white/25"
                  } disabled:opacity-45`}
                >
                  {busy ? (
                    "Установка..."
                  ) : hasMajor ? (
                    <>
                      <CheckCircle size={13} weight="fill" />
                      Java {major}
                    </>
                  ) : (
                    <>
                      <DownloadSimple size={13} />
                      Установить {major}
                    </>
                  )}
                </button>
              );
            })}
          </div>
        </div>

        {loadingJava ? (
          <div className="h-20 rounded-xl bg-white/5 animate-pulse" />
        ) : javas.length === 0 ? (
          <div className="rounded-xl border border-dashed border-white/10 p-6 text-center text-xs text-zinc-500">
            Java не найдена в системе. Нажмите на нужную версию выше или включите автоустановку.
          </div>
        ) : (
          <div className="divide-y divide-white/[0.06] rounded-xl border border-white/[0.07] bg-[#090B0F]/80">
            {javas.map((j) => (
              <div key={j.path} className="flex items-center justify-between px-4 py-3 gap-4">
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="rounded-md bg-emerald-500/15 border border-emerald-500/25 px-2 py-0.5 text-[11px] font-mono font-semibold text-emerald-300">
                      Java {j.major}
                    </span>
                    <span className="text-xs text-zinc-300 truncate">{j.source}</span>
                  </div>
                  <p className="text-[11px] font-mono text-zinc-500 truncate mt-1">{j.path}</p>
                </div>
              </div>
            ))}
          </div>
        )}
      </SpotlightCard>

      {/* Section 3: Global Launcher Settings */}
      <SpotlightCard className="p-5 space-y-4">
        <div className="flex items-center gap-2.5 border-b border-white/[0.07] pb-3">
          <div className="h-7 w-7 rounded-lg bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
            <SlidersHorizontal size={15} weight="duotone" />
          </div>
          <h2 className="text-sm font-semibold text-zinc-100">Общие параметры</h2>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 gap-5 max-w-3xl">
          <div className="flex flex-col gap-2">
            <div className="flex justify-between text-xs">
              <span className="text-zinc-300">RAM по умолчанию для новых профилей</span>
              <span className="font-mono text-emerald-400 font-semibold tabular-nums">
                {(defaultRam / 1024).toFixed(1)} ГБ
              </span>
            </div>
            <input
              type="range"
              min={1024}
              max={16384}
              step={512}
              value={defaultRam}
              onChange={(e) => setDefaultRam(Number(e.target.value))}
            />
          </div>

          <div className="flex flex-col gap-2">
            <label className="text-xs text-zinc-300">
              Корневая папка Minecraft (assets / libraries / versions)
            </label>
            <div className="flex gap-2">
              <input
                type="text"
                value={mcRoot}
                onChange={(e) => setMcRoot(e.target.value)}
                className="flex-1 rounded-xl border border-white/[0.1] bg-[#090B0F] px-3 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500/60 focus:outline-none"
              />
              <button
                type="button"
                onClick={() => api.openFolder(mcRoot)}
                className="p-2.5 rounded-xl glass-panel text-zinc-300 hover:text-white transition-colors"
                title="Открыть папку"
              >
                <FolderOpen size={15} />
              </button>
            </div>
          </div>
        </div>

        <button
          type="button"
          onClick={() => setTurboMode((v) => !v)}
          className="flex items-center justify-between gap-4 max-w-2xl rounded-xl border border-emerald-500/20 bg-emerald-500/[0.06] px-4 py-3 text-left hover:border-emerald-500/35 transition-colors"
        >
          <div>
            <div className="text-xs font-semibold text-emerald-200">
              Турбо-режим производительности (Дискретная GPU + ZGC / G1GC + приоритет)
            </div>
            <div className="text-[11px] text-zinc-400 mt-0.5">
              Автоматически переводит Java на дискретную видеокарту (NVIDIA/AMD), включает сборщик мусора без фризов и повышает приоритет процесса.
            </div>
          </div>
          <span
            className={`relative inline-flex h-5 w-9 shrink-0 rounded-full transition-colors ${
              turboMode ? "bg-emerald-500" : "bg-zinc-700"
            }`}
          >
            <span
              className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-zinc-950 transition-transform ${
                turboMode ? "translate-x-4" : "translate-x-0"
              }`}
            />
          </span>
        </button>

        <button
          type="button"
          onClick={() => setAutoJava((v) => !v)}
          className="flex items-center justify-between gap-4 max-w-2xl rounded-xl border border-white/[0.07] bg-[#0A0D13] px-4 py-3 text-left hover:border-white/15 transition-colors"
        >
          <span className="text-xs text-zinc-300">
            Автоматически скачивать нужную версию Java (8 / 17 / 21 / 25) при запуске игры
          </span>
          <span
            className={`relative inline-flex h-5 w-9 shrink-0 rounded-full transition-colors ${
              autoJava ? "bg-emerald-500" : "bg-zinc-700"
            }`}
          >
            <span
              className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-zinc-950 transition-transform ${
                autoJava ? "translate-x-4" : "translate-x-0"
              }`}
            />
          </span>
        </button>

        <div className="pt-1">
          <button
            type="button"
            onClick={handleSaveGlobal}
            className="rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-5 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 active:scale-[0.98] transition-all shadow-[inset_0_1px_0_rgba(255,255,255,0.35)]"
          >
            Сохранить общие настройки
          </button>
        </div>
      </SpotlightCard>
      {/* Section 4: Launcher Self-Updates (GitHub Releases / Custom URL) */}
      <SpotlightCard className="p-5 space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3 border-b border-white/[0.07] pb-3">
          <div className="flex items-center gap-2.5">
            <div className="h-7 w-7 rounded-lg bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-400">
              <ArrowsClockwise size={15} weight="duotone" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-zinc-100">Обновления лаунчера</h2>
              <p className="text-[11px] text-zinc-500">
                При пуше в GitHub (ветка main) лаунчер сам собирается и предлагает обновление в 1 клик
              </p>
            </div>
          </div>
          <span className="rounded-md bg-emerald-500/15 border border-emerald-500/30 px-2.5 py-0.5 text-[11px] font-mono font-semibold text-emerald-300">
            v{launcherVersion}
          </span>
        </div>

        <div className="flex flex-col gap-2 max-w-2xl">
          <label className="text-xs text-zinc-300">
            GitHub-репозиторий (<span className="font-mono text-zinc-400">owner/repo</span>) или прямой URL JSON-манифеста
          </label>
          <div className="flex flex-wrap gap-2.5">
            <input
              type="text"
              value={updateRepo}
              onChange={(e) => setUpdateRepo(e.target.value)}
              placeholder="например, ragromid/kraft-launcher или http://92.6.89.48:8080/update.json"
              className="flex-1 min-w-[260px] rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2 text-xs font-mono text-zinc-100 placeholder:text-zinc-600 focus:border-emerald-500/60 focus:outline-none"
            />
            <button
              type="button"
              disabled={checkingUpdate || updatingApp}
              onClick={handleCheckUpdates}
              className="flex items-center gap-1.5 rounded-xl border border-emerald-500/35 bg-emerald-500/14 px-4 py-2 text-xs font-semibold text-emerald-300 hover:bg-emerald-500/22 disabled:opacity-50 active:scale-[0.98] transition-all"
            >
              <ArrowsClockwise size={14} className={checkingUpdate ? "animate-spin" : ""} />
              {checkingUpdate ? "Проверка..." : "Проверить"}
            </button>
          </div>
        </div>

        <button
          type="button"
          onClick={() => setAutoCheckUpdates((v) => !v)}
          className="flex items-center justify-between gap-4 max-w-2xl rounded-xl border border-white/[0.07] bg-[#0A0D13] px-4 py-3 text-left hover:border-white/15 transition-colors"
        >
          <span className="text-xs text-zinc-300">
            Автоматически проверять обновления лаунчера при каждом запуске
          </span>
          <span
            className={`relative inline-flex h-5 w-9 shrink-0 rounded-full transition-colors ${
              autoCheckUpdates ? "bg-emerald-500" : "bg-zinc-700"
            }`}
          >
            <span
              className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-zinc-950 transition-transform ${
                autoCheckUpdates ? "translate-x-4" : "translate-x-0"
              }`}
            />
          </span>
        </button>

        {(lastCheckResult?.updateAvailable || availableUpdate?.updateAvailable) && (
          <div className="max-w-2xl rounded-xl border border-emerald-500/35 bg-emerald-500/10 p-4 space-y-3">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <div className="text-xs font-bold text-white">
                  Новая версия v{(availableUpdate ?? lastCheckResult)!.latestVersion} готова к установке
                </div>
                {updateProgress && (
                  <div className="text-[11px] font-mono text-emerald-300 mt-1">
                    {updateProgress.message} ({Math.round(updateProgress.percent)}%)
                  </div>
                )}
              </div>
              <button
                type="button"
                disabled={updatingApp}
                onClick={() => onInstallUpdate((availableUpdate ?? lastCheckResult)!)}
                className="flex items-center gap-1.5 rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-4 py-2 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 disabled:opacity-50 active:scale-[0.98] transition-all"
              >
                <DownloadSimple size={14} weight="bold" />
                {updatingApp ? "Установка..." : "Обновить и перезапустить"}
              </button>
            </div>
            {updateProgress && (
              <div className="h-1.5 w-full rounded-full bg-white/[0.1] overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-emerald-500 to-emerald-300 rounded-full transition-all"
                  style={{ width: `${Math.min(100, Math.max(3, updateProgress.percent))}%` }}
                />
              </div>
            )}
          </div>
        )}
      </SpotlightCard>
    </div>
  );
};
