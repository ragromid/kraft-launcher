import React, { useEffect, useState } from "react";
import { motion } from "framer-motion";
import {
  DownloadSimple,
  FolderOpen,
  Package,
  X,
  CheckCircle,
  WarningCircle,
} from "@phosphor-icons/react";
import { api, formatLoaderLabel } from "../lib/api";
import type {
  AppConfig,
  LoaderVersionInfo,
  LocalVersionSummary,
  McVersionInfo,
  ModLoader,
} from "../lib/types";
import { LoaderCrest } from "./LoaderCrest";

interface CreateProfileModalProps {
  onClose: () => void;
  onCreated: (cfg: AppConfig) => void;
}

const LOADERS: { id: ModLoader; label: string; desc: string }[] = [
  { id: "vanilla", label: "Vanilla", desc: "Оригинальный Minecraft" },
  { id: "fabric", label: "Fabric", desc: "Лёгкий и быстрый загрузчик" },
  { id: "neoforge", label: "NeoForge", desc: "Современный форк Forge (1.20.4+ / 26.x)" },
  { id: "forge", label: "Forge", desc: "Классический загрузчик модов" },
];

export const CreateProfileModal: React.FC<CreateProfileModalProps> = ({
  onClose,
  onCreated,
}) => {
  const [mode, setMode] = useState<"create" | "import">("create");
  const [name, setName] = useState("");
  const [mcVersions, setMcVersions] = useState<McVersionInfo[]>([]);
  const [includeSnapshots, setIncludeSnapshots] = useState(false);
  const [loadingVersions, setLoadingVersions] = useState(true);
  const [mcVersion, setMcVersion] = useState("26.4.1");
  const [loader, setLoader] = useState<ModLoader>("fabric");
  const [loaderVersions, setLoaderVersions] = useState<LoaderVersionInfo[]>([]);
  const [loadingLoaders, setLoadingLoaders] = useState(false);
  const [loaderVersion, setLoaderVersion] = useState("");
  const [ramMb, setRamMb] = useState(4096);
  const [serverAddress, setServerAddress] = useState("92.6.89.48");
  const [autoConnect, setAutoConnect] = useState(true);

  const [localVersions, setLocalVersions] = useState<LocalVersionSummary[]>([]);
  const [loadingLocal, setLoadingLocal] = useState(false);
  const [importHint, setImportHint] = useState("26.3");

  const [submitting, setSubmitting] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    setLoadingVersions(true);
    api
      .getMcVersions(includeSnapshots)
      .then((list) => {
        if (!active) return;
        setMcVersions(list);
        if (list.length > 0 && !list.some((v) => v.id === mcVersion)) {
          setMcVersion(list[0].id);
        }
      })
      .catch((e) => active && setError(String(e)))
      .finally(() => active && setLoadingVersions(false));
    return () => {
      active = false;
    };
  }, [includeSnapshots]);

  useEffect(() => {
    if (loader === "vanilla" || !mcVersion) {
      setLoaderVersions([]);
      setLoaderVersion("");
      return;
    }
    let active = true;
    setLoadingLoaders(true);
    api
      .getLoaderVersions(loader, mcVersion)
      .then((list) => {
        if (!active) return;
        setLoaderVersions(list);
        setLoaderVersion(list[0]?.version ?? "");
      })
      .catch(() => {
        if (active) {
          setLoaderVersions([]);
          setLoaderVersion("");
        }
      })
      .finally(() => active && setLoadingLoaders(false));
    return () => {
      active = false;
    };
  }, [loader, mcVersion]);

  useEffect(() => {
    if (mode !== "import") return;
    let active = true;
    setLoadingLocal(true);
    api
      .scanLocalVersions()
      .then((list) => active && setLocalVersions(list))
      .catch((e) => active && setError(String(e)))
      .finally(() => active && setLoadingLocal(false));
    return () => {
      active = false;
    };
  }, [mode]);

  const handleCreate = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    const finalName = name.trim() || `${formatLoaderLabel(loader)} ${mcVersion}`;
    setSubmitting(true);
    try {
      const cfg = await api.createProfile({
        name: finalName,
        mcVersion,
        loader,
        loaderVersion: loader === "vanilla" ? null : loaderVersion || null,
        ramMb,
        serverAddress: serverAddress.trim() || null,
        autoConnect,
      });
      onCreated(cfg);
    } catch (err) {
      setError(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  const handleImport = async (ver: LocalVersionSummary) => {
    setError(null);
    setSubmitting(true);
    try {
      const cfg = await api.importLocalVersion(ver.id, importHint.trim() || ver.id);
      onCreated(cfg);
    } catch (err) {
      setError(String(err));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-40 flex items-center justify-center bg-black/75 backdrop-blur-md p-4"
      onClick={onClose}
    >
      <motion.div
        initial={{ opacity: 0, scale: 0.96, y: 10 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.96, y: 10 }}
        transition={{ type: "spring", stiffness: 260, damping: 24 }}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-xl rounded-2xl glass-panel overflow-hidden"
      >
        {/* Header */}
        <div className="flex items-center justify-between px-6 py-4 border-b border-white/[0.08] bg-white/[0.02]">
          <div className="flex bg-[#090B0F] p-1 rounded-xl border border-white/[0.08]">
            <button
              type="button"
              onClick={() => setMode("create")}
              className={`px-3.5 py-1.5 text-xs font-semibold rounded-lg transition-all ${
                mode === "create"
                  ? "bg-emerald-500/18 text-emerald-300 border border-emerald-500/30"
                  : "text-zinc-400 hover:text-zinc-200 border border-transparent"
              }`}
            >
              Новый профиль
            </button>
            <button
              type="button"
              onClick={() => setMode("import")}
              className={`px-3.5 py-1.5 text-xs font-semibold rounded-lg transition-all ${
                mode === "import"
                  ? "bg-emerald-500/18 text-emerald-300 border border-emerald-500/30"
                  : "text-zinc-400 hover:text-zinc-200 border border-transparent"
              }`}
            >
              Импорт из .minecraft
            </button>
          </div>

          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-zinc-100 hover:bg-white/8 transition-colors"
            aria-label="Закрыть"
          >
            <X size={18} />
          </button>
        </div>

        {error && (
          <div className="mx-6 mt-4 flex items-start gap-2.5 rounded-xl border border-red-500/30 bg-red-500/10 px-3.5 py-2.5 text-xs text-red-200">
            <WarningCircle size={16} className="shrink-0 mt-0.5 text-red-400" />
            <span>{error}</span>
          </div>
        )}

        {mode === "create" ? (
          <form onSubmit={handleCreate} className="p-6 space-y-5 max-h-[75vh] overflow-y-auto">
            {/* Profile name */}
            <div className="flex flex-col gap-2">
              <label className="text-xs font-medium text-zinc-300">Название профиля</label>
              <input
                type="text"
                value={name}
                onChange={(e) => setName(e.target.value)}
                placeholder={`${formatLoaderLabel(loader)} ${mcVersion}`}
                className="w-full rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2.5 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500/60 focus:outline-none"
              />
            </div>

            {/* MC Version */}
            <div className="flex flex-col gap-2">
              <div className="flex items-center justify-between">
                <label className="text-xs font-medium text-zinc-300">Версия Minecraft</label>
                <label className="flex items-center gap-2 text-xs text-zinc-400 cursor-pointer select-none">
                  <input
                    type="checkbox"
                    checked={includeSnapshots}
                    onChange={(e) => setIncludeSnapshots(e.target.checked)}
                    className="rounded border-white/20 bg-[#090B0F] accent-emerald-500"
                  />
                  Снапшоты
                </label>
              </div>
              {loadingVersions ? (
                <div className="h-10 w-full rounded-xl bg-white/5 animate-pulse" />
              ) : (
                <select
                  value={mcVersion}
                  onChange={(e) => setMcVersion(e.target.value)}
                  className="w-full rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2.5 text-sm font-mono text-zinc-100 focus:border-emerald-500/60 focus:outline-none"
                >
                  {mcVersions.map((v) => (
                    <option key={v.id} value={v.id}>
                      {v.id} {v.versionType !== "release" ? `(${v.versionType})` : ""}
                    </option>
                  ))}
                </select>
              )}
            </div>

            {/* Loader selector with LoaderCrest */}
            <div className="flex flex-col gap-2">
              <label className="text-xs font-medium text-zinc-300">Загрузчик модов</label>
              <div className="grid grid-cols-2 gap-2.5">
                {LOADERS.map((l) => {
                  const active = loader === l.id;
                  return (
                    <button
                      key={l.id}
                      type="button"
                      onClick={() => setLoader(l.id)}
                      className={`text-left rounded-xl border px-3.5 py-3 transition-all active:scale-[0.98] ${
                        active
                          ? "border-emerald-500/60 bg-emerald-500/12 text-zinc-100 shadow-[inset_0_1px_0_rgba(255,255,255,0.08)]"
                          : "border-white/[0.08] bg-[#090B0F]/85 text-zinc-400 hover:border-white/20 hover:text-zinc-200"
                      }`}
                    >
                      <div className="flex items-center justify-between gap-2">
                        <div className="flex items-center gap-2">
                          <LoaderCrest loader={l.id} size={18} />
                          <span className="text-sm font-semibold">{l.label}</span>
                        </div>
                        {active && <CheckCircle size={15} weight="fill" className="text-emerald-400" />}
                      </div>
                      <p className="text-[11px] text-zinc-500 mt-1 leading-snug">{l.desc}</p>
                    </button>
                  );
                })}
              </div>
            </div>

            {/* Loader version */}
            {loader !== "vanilla" && (
              <div className="flex flex-col gap-2">
                <label className="text-xs font-medium text-zinc-300">
                  Версия {formatLoaderLabel(loader)}
                </label>
                {loadingLoaders ? (
                  <div className="h-10 w-full rounded-xl bg-white/5 animate-pulse" />
                ) : loaderVersions.length > 0 ? (
                  <select
                    value={loaderVersion}
                    onChange={(e) => setLoaderVersion(e.target.value)}
                    className="w-full rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2.5 text-sm font-mono text-zinc-100 focus:border-emerald-500/60 focus:outline-none"
                  >
                    {loaderVersions.map((lv) => (
                      <option key={lv.version} value={lv.version}>
                        {lv.version} {lv.stable ? "" : "(beta)"}
                      </option>
                    ))}
                  </select>
                ) : (
                  <div className="rounded-xl border border-amber-500/20 bg-amber-500/10 px-3.5 py-2.5 text-xs text-amber-200">
                    Для Minecraft {mcVersion} не найдено релизов {formatLoaderLabel(loader)}.
                  </div>
                )}
              </div>
            )}

            {/* RAM + Server quick fields */}
            <div className="grid grid-cols-1 sm:grid-cols-2 gap-4 pt-3 border-t border-white/[0.08]">
              <div className="flex flex-col gap-2">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-medium text-zinc-300">Память RAM</span>
                  <span className="font-mono text-emerald-400 font-semibold tabular-nums">
                    {(ramMb / 1024).toFixed(1)} ГБ
                  </span>
                </div>
                <input
                  type="range"
                  min={1024}
                  max={16384}
                  step={512}
                  value={ramMb}
                  onChange={(e) => setRamMb(Number(e.target.value))}
                  className="w-full"
                />
              </div>

              <div className="flex flex-col gap-2">
                <label className="text-xs font-medium text-zinc-300">Сервер (опционально)</label>
                <input
                  type="text"
                  value={serverAddress}
                  onChange={(e) => setServerAddress(e.target.value)}
                  placeholder="92.6.89.48"
                  className="w-full rounded-xl border border-white/[0.1] bg-[#090B0F] px-3 py-2 text-xs font-mono text-zinc-100 placeholder:text-zinc-600 focus:border-emerald-500/60 focus:outline-none"
                />
                {serverAddress.trim() && (
                  <label className="flex items-center gap-2 text-xs text-zinc-400 cursor-pointer">
                    <input
                      type="checkbox"
                      checked={autoConnect}
                      onChange={(e) => setAutoConnect(e.target.checked)}
                      className="accent-emerald-500"
                    />
                    Автоподключение при запуске
                  </label>
                )}
              </div>
            </div>

            <div className="flex justify-end gap-2.5 pt-2">
              <button
                type="button"
                onClick={onClose}
                className="px-4 py-2 text-xs font-medium rounded-xl border border-white/10 text-zinc-300 hover:bg-white/5 transition-colors"
              >
                Отмена
              </button>
              <button
                type="submit"
                disabled={submitting || (loader !== "vanilla" && loaderVersions.length === 0)}
                className="px-5 py-2 text-xs font-bold rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 disabled:opacity-40 transition-all active:scale-[0.98]"
              >
                {submitting ? "Создание..." : "Создать профиль"}
              </button>
            </div>
          </form>
        ) : (
          <div className="p-6 space-y-4 max-h-[75vh] overflow-y-auto">
            <div className="flex flex-col gap-2">
              <label className="text-xs font-medium text-zinc-300">
                Подсказка версии Minecraft (для поиска модов в Modrinth)
              </label>
              <input
                type="text"
                value={importHint}
                onChange={(e) => setImportHint(e.target.value)}
                placeholder="например, 26.3 или 26.4.1"
                className="w-full rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2 text-xs font-mono text-zinc-100 focus:border-emerald-500/60 focus:outline-none"
              />
            </div>

            {loadingLocal ? (
              <div className="space-y-2.5">
                {[0, 1, 2].map((i) => (
                  <div key={i} className="h-14 rounded-xl bg-white/5 animate-pulse" />
                ))}
              </div>
            ) : localVersions.length === 0 ? (
              <div className="rounded-xl border border-dashed border-white/10 p-8 text-center">
                <FolderOpen size={28} className="mx-auto text-zinc-500 mb-2" />
                <p className="text-sm text-zinc-300">Локальные версии не найдены</p>
                <p className="text-xs text-zinc-500 mt-1">
                  Проверьте путь к папке .minecraft в настройках лаунчера.
                </p>
              </div>
            ) : (
              <div className="divide-y divide-white/[0.07] rounded-xl border border-white/[0.08] bg-[#090B0F]/85">
                {localVersions.map((ver) => (
                  <div
                    key={ver.id}
                    className="flex items-center justify-between px-4 py-3 hover:bg-white/[0.03] transition-colors"
                  >
                    <div className="flex items-center gap-3 min-w-0">
                      <div className="h-9 w-9 rounded-lg bg-white/[0.04] border border-white/[0.08] flex items-center justify-center shrink-0">
                        <LoaderCrest loader={ver.detectedLoader} size={18} />
                      </div>
                      <div className="min-w-0">
                        <div className="flex items-center gap-2">
                          <span className="text-sm font-medium text-zinc-100 truncate">
                            {ver.id}
                          </span>
                          <span className="rounded px-1.5 py-0.5 text-[10px] font-mono uppercase bg-white/[0.06] text-zinc-300">
                            {formatLoaderLabel(ver.detectedLoader)}
                          </span>
                        </div>
                        <p className="text-[11px] text-zinc-500 mt-0.5 flex items-center gap-1.5">
                          <Package size={12} />
                          <span>{ver.modCount} модов в папке версии</span>
                        </p>
                      </div>
                    </div>
                    <button
                      type="button"
                      disabled={submitting}
                      onClick={() => handleImport(ver)}
                      className="flex items-center gap-1.5 rounded-lg bg-emerald-500/15 border border-emerald-500/35 px-3 py-1.5 text-xs font-semibold text-emerald-300 hover:bg-emerald-500/25 transition-all active:scale-[0.98]"
                    >
                      <DownloadSimple size={14} />
                      Импорт
                    </button>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </motion.div>
    </div>
  );
};
