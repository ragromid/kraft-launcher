import React, { useEffect, useState } from "react";
import {
  MagnifyingGlass,
  DownloadSimple,
  Trash,
  FolderOpen,
  Package,
  Check,
  WarningCircle,
  ArrowDown,
  Lightning,
} from "@phosphor-icons/react";
import { api, formatBytes, formatLoaderLabel } from "../lib/api";
import type { InstalledMod, ModrinthProjectHit, Profile } from "../lib/types";
import { LoaderCrest } from "./LoaderCrest";
import { SpotlightCard } from "./SpotlightCard";

interface ModsViewProps {
  activeProfile: Profile | null;
}

function formatDownloads(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(n >= 100_000 ? 0 : 1)}K`;
  return String(n);
}

export const ModsView: React.FC<ModsViewProps> = ({ activeProfile }) => {
  const [subTab, setSubTab] = useState<"installed" | "modrinth">("installed");
  const [installed, setInstalled] = useState<InstalledMod[]>([]);
  const [loadingInstalled, setLoadingInstalled] = useState(false);
  const [localFilter, setLocalFilter] = useState("");
  const [statusFilter, setStatusFilter] = useState<"all" | "enabled" | "disabled">("all");

  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<ModrinthProjectHit[]>([]);
  const [searching, setSearching] = useState(false);
  const [installDeps, setInstallDeps] = useState(true);
  const [installingId, setInstallingId] = useState<string | null>(null);
  const [installedIds, setInstalledIds] = useState<Record<string, string[]>>({});
  const [boostingFps, setBoostingFps] = useState(false);
  const [boostNotice, setBoostNotice] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  const loadInstalled = async () => {
    if (!activeProfile) return;
    setLoadingInstalled(true);
    setError(null);
    try {
      const list = await api.listProfileMods(activeProfile.id);
      setInstalled(list);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoadingInstalled(false);
    }
  };

  useEffect(() => {
    loadInstalled();
  }, [activeProfile?.id]);

  const runSearch = async (q = query) => {
    if (!activeProfile) return;
    setSearching(true);
    setError(null);
    try {
      const list = await api.searchModrinthMods(q, activeProfile.mcVersion, activeProfile.loader);
      setHits(list);
    } catch (e) {
      setError(String(e));
    } finally {
      setSearching(false);
    }
  };

  useEffect(() => {
    if (subTab === "modrinth" && activeProfile && hits.length === 0) {
      runSearch("");
    }
  }, [subTab, activeProfile?.id]);

  const handleToggle = async (mod: InstalledMod) => {
    try {
      await api.toggleProfileMod(mod.path);
      await loadInstalled();
    } catch (e) {
      setError(String(e));
    }
  };

  const handleDelete = async (mod: InstalledMod) => {
    try {
      await api.deleteProfileMod(mod.path);
      await loadInstalled();
    } catch (e) {
      setError(String(e));
    }
  };

  const handleInstall = async (hit: ModrinthProjectHit) => {
    if (!activeProfile) return;
    setInstallingId(hit.projectId);
    setError(null);
    try {
      const files = await api.installModrinthMod(activeProfile.id, hit.projectId, installDeps);
      setInstalledIds((prev) => ({ ...prev, [hit.projectId]: files }));
      await loadInstalled();
    } catch (e) {
      setError(String(e));
    } finally {
      setInstallingId(null);
    }
  };

  const handleInstallFpsPack = async () => {
    if (!activeProfile) return;
    setBoostingFps(true);
    setError(null);
    setBoostNotice(null);
    try {
      const files = await api.installFpsPack(activeProfile.id);
      setBoostNotice(`Установлен FPS-пак (${files.length} модов): ${files.join(", ")}`);
      await loadInstalled();
    } catch (e) {
      setError(String(e));
    } finally {
      setBoostingFps(false);
    }
  };

  if (!activeProfile) {
    return (
      <div className="h-full flex items-center justify-center text-sm text-zinc-500">
        Сначала выберите или создайте профиль.
      </div>
    );
  }

  const activeCount = installed.filter((m) => m.enabled).length;
  const filteredLocal = installed.filter((m) => {
    if (statusFilter === "enabled" && !m.enabled) return false;
    if (statusFilter === "disabled" && m.enabled) return false;
    return m.filename.toLowerCase().includes(localFilter.toLowerCase());
  });

  return (
    <div className="h-full flex flex-col min-h-0 bg-[#090B0F]">
      {/* Header */}
      <div className="px-7 py-5 border-b border-white/[0.08] bg-gradient-to-r from-[#0E131B] via-[#0B0F16] to-[#090B0F] flex flex-wrap items-center justify-between gap-4">
        <div className="flex items-center gap-3.5 min-w-0">
          <div className="h-10 w-10 rounded-xl glass-panel flex items-center justify-center shrink-0">
            <LoaderCrest loader={activeProfile.loader} size={22} />
          </div>
          <div className="min-w-0">
            <h1 className="text-xl font-bold tracking-tight text-white truncate">
              Моды — {activeProfile.name}
            </h1>
            <p className="text-xs text-zinc-400 mt-0.5 font-mono">
              MC {activeProfile.mcVersion} · {formatLoaderLabel(activeProfile.loader)} ·{" "}
              <span className="text-emerald-400">{activeCount} активных</span>
            </p>
          </div>
        </div>

        <div className="flex items-center gap-3">
          <div className="flex rounded-xl border border-white/[0.09] bg-[#090B0F]/90 p-1">
            <button
              type="button"
              onClick={() => setSubTab("installed")}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-all ${
                subTab === "installed"
                  ? "bg-emerald-500/18 text-emerald-300 border border-emerald-500/30"
                  : "text-zinc-400 hover:text-zinc-200 border border-transparent"
              }`}
            >
              Установленные ({installed.length})
            </button>
            <button
              type="button"
              onClick={() => setSubTab("modrinth")}
              className={`px-3.5 py-1.5 rounded-lg text-xs font-semibold transition-all ${
                subTab === "modrinth"
                  ? "bg-emerald-500/18 text-emerald-300 border border-emerald-500/30"
                  : "text-zinc-400 hover:text-zinc-200 border border-transparent"
              }`}
            >
              Каталог Modrinth
            </button>
          </div>

          {activeProfile.loader !== "vanilla" && (
            <button
              type="button"
              disabled={boostingFps}
              onClick={handleInstallFpsPack}
              className="flex items-center gap-1.5 rounded-xl border border-emerald-500/35 bg-emerald-500/15 px-3.5 py-2 text-xs font-semibold text-emerald-300 hover:bg-emerald-500/25 disabled:opacity-50 transition-all active:scale-[0.98]"
              title="Автоматически установить Sodium, Lithium, FerriteCore, ImmediatelyFast, EntityCulling и BadOptimizations"
            >
              <Lightning size={15} weight="fill" />
              {boostingFps ? "Установка FPS-пака..." : "FPS-пак"}
            </button>
          )}

          <button
            type="button"
            onClick={() => api.openFolder(`${activeProfile.gameDir}\\mods`)}
            className="flex items-center gap-1.5 rounded-xl glass-panel px-3.5 py-2 text-xs font-medium text-zinc-200 hover:text-white hover:border-white/20 transition-all active:scale-[0.98]"
          >
            <FolderOpen size={15} />
            Папка mods
          </button>
        </div>
      </div>

      {error && (
        <div className="mx-7 mt-4 flex items-center gap-2 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-2.5 text-xs text-red-200">
          <WarningCircle size={15} className="text-red-400 shrink-0" />
          <span>{error}</span>
        </div>
      )}

      {boostNotice && (
        <div className="mx-7 mt-4 flex items-center gap-2 rounded-xl border border-emerald-500/30 bg-emerald-500/10 px-4 py-2.5 text-xs text-emerald-200">
          <Lightning size={15} weight="fill" className="text-emerald-400 shrink-0" />
          <span className="break-words">{boostNotice}</span>
        </div>
      )}

      {subTab === "installed" ? (
        <div className="flex-1 flex flex-col min-h-0 px-7 py-5">
          <div className="flex flex-wrap items-center justify-between gap-3 mb-4">
            <div className="relative flex-1 min-w-[220px] max-w-md">
              <MagnifyingGlass
                size={15}
                className="absolute left-3.5 top-1/2 -translate-y-1/2 text-zinc-500"
              />
              <input
                type="text"
                value={localFilter}
                onChange={(e) => setLocalFilter(e.target.value)}
                placeholder="Фильтр по названию файла..."
                className="w-full rounded-xl border border-white/[0.09] bg-[#0F131A] pl-10 pr-3.5 py-2 text-xs text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500/60 focus:outline-none"
              />
            </div>

            <div className="flex items-center gap-1 rounded-lg border border-white/[0.07] bg-[#0D1017] p-0.5 text-[11px]">
              {(
                [
                  { id: "all", label: "Все" },
                  { id: "enabled", label: "Активные" },
                  { id: "disabled", label: "Отключённые" },
                ] as const
              ).map((f) => (
                <button
                  key={f.id}
                  type="button"
                  onClick={() => setStatusFilter(f.id)}
                  className={`rounded-md px-2.5 py-1 font-medium transition-colors ${
                    statusFilter === f.id
                      ? "bg-white/[0.1] text-white"
                      : "text-zinc-400 hover:text-zinc-200"
                  }`}
                >
                  {f.label}
                </button>
              ))}
            </div>
          </div>

          <div className="flex-1 overflow-y-auto rounded-2xl glass-panel">
            {loadingInstalled ? (
              <div className="p-4 space-y-2.5">
                {[0, 1, 2, 3].map((i) => (
                  <div key={i} className="h-12 rounded-xl bg-white/5 animate-pulse" />
                ))}
              </div>
            ) : filteredLocal.length === 0 ? (
              <div className="h-full flex flex-col items-center justify-center p-10 text-center">
                <div className="h-12 w-12 rounded-2xl bg-white/[0.04] border border-white/[0.08] flex items-center justify-center mb-3">
                  <Package size={24} className="text-zinc-500" />
                </div>
                <p className="text-sm font-semibold text-zinc-200">
                  {installed.length === 0 ? "Папка модов пуста" : "Ничего не найдено"}
                </p>
                <p className="text-xs text-zinc-500 mt-1 max-w-sm">
                  {installed.length === 0
                    ? "Откройте «Каталог Modrinth», чтобы установить моды и их зависимости в один клик."
                    : "Попробуйте изменить фильтр или строку поиска."}
                </p>
              </div>
            ) : (
              <div className="divide-y divide-white/[0.06]">
                {filteredLocal.map((mod) => (
                  <div
                    key={mod.path}
                    className="flex items-center justify-between px-5 py-3.5 hover:bg-white/[0.025] transition-colors"
                  >
                    <div className="flex items-center gap-3 min-w-0 pr-4">
                      <span
                        className={`h-2 w-2 rounded-full shrink-0 ${
                          mod.enabled ? "bg-emerald-400" : "bg-zinc-600"
                        }`}
                      />
                      <div className="min-w-0">
                        <p
                          className={`text-[13px] font-mono truncate ${
                            mod.enabled ? "text-zinc-100" : "text-zinc-500 line-through"
                          }`}
                        >
                          {mod.filename}
                        </p>
                        <p className="text-[11px] font-mono text-zinc-500 mt-0.5">
                          {formatBytes(mod.sizeBytes)}
                        </p>
                      </div>
                    </div>
                    <div className="flex items-center gap-3 shrink-0">
                      <button
                        type="button"
                        onClick={() => handleToggle(mod)}
                        className={`relative h-5 w-9 rounded-full transition-colors ${
                          mod.enabled ? "bg-emerald-500" : "bg-zinc-700"
                        }`}
                        title={mod.enabled ? "Отключить" : "Включить"}
                      >
                        <span
                          className={`absolute top-0.5 left-0.5 h-4 w-4 rounded-full bg-zinc-950 transition-transform ${
                            mod.enabled ? "translate-x-4" : "translate-x-0"
                          }`}
                        />
                      </button>
                      <button
                        type="button"
                        onClick={() => handleDelete(mod)}
                        className="p-1.5 rounded-lg text-zinc-500 hover:text-red-400 hover:bg-red-500/10 transition-colors"
                        title="Удалить файл"
                      >
                        <Trash size={15} />
                      </button>
                    </div>
                  </div>
                ))}
              </div>
            )}
          </div>
        </div>
      ) : (
        <div className="flex-1 flex flex-col min-h-0 px-7 py-5">
          {activeProfile.loader === "vanilla" && (
            <div className="mb-4 rounded-xl border border-amber-500/25 bg-amber-500/10 px-4 py-2.5 text-xs text-amber-200">
              Выбран профиль Vanilla — моды загрузятся в папку mods, но для их запуска создайте профиль с Fabric, NeoForge или Forge.
            </div>
          )}

          <form
            onSubmit={(e) => {
              e.preventDefault();
              runSearch(query);
            }}
            className="flex flex-wrap items-center gap-3 mb-4"
          >
            <div className="relative flex-1 min-w-[240px]">
              <MagnifyingGlass
                size={15}
                className="absolute left-3.5 top-1/2 -translate-y-1/2 text-zinc-500"
              />
              <input
                type="text"
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder="Поиск модов в Modrinth (Sodium, Iris, Naturalist, Xaero)..."
                className="w-full rounded-xl border border-white/[0.1] bg-[#0F131A] pl-10 pr-3.5 py-2.5 text-sm text-zinc-100 placeholder:text-zinc-500 focus:border-emerald-500/60 focus:outline-none"
              />
            </div>
            <button
              type="submit"
              disabled={searching}
              className="rounded-xl bg-gradient-to-b from-emerald-400 to-emerald-500 px-5 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-400 active:scale-[0.98] transition-all shadow-[inset_0_1px_0_rgba(255,255,255,0.35)]"
            >
              {searching ? "Поиск..." : "Найти"}
            </button>
            <label className="flex items-center gap-2 text-xs text-zinc-400 cursor-pointer select-none">
              <input
                type="checkbox"
                checked={installDeps}
                onChange={(e) => setInstallDeps(e.target.checked)}
                className="accent-emerald-500"
              />
              Автоустановка зависимостей
            </label>
          </form>

          <div className="flex-1 overflow-y-auto pr-1">
            {searching ? (
              <div className="grid grid-cols-1 xl:grid-cols-2 gap-3.5">
                {[0, 1, 2, 3, 4, 5].map((i) => (
                  <div key={i} className="h-28 rounded-xl bg-white/[0.04] animate-pulse" />
                ))}
              </div>
            ) : hits.length === 0 ? (
              <div className="rounded-2xl border border-dashed border-white/10 p-12 text-center text-sm text-zinc-500">
                По запросу для {activeProfile.mcVersion} ({formatLoaderLabel(activeProfile.loader)}) ничего не найдено.
              </div>
            ) : (
              <div className="grid grid-cols-1 xl:grid-cols-2 gap-3.5 pb-4">
                {hits.map((hit) => {
                  const isBusy = installingId === hit.projectId;
                  const justInstalled = installedIds[hit.projectId];
                  return (
                    <SpotlightCard
                      key={hit.projectId}
                      className="p-4 flex flex-col justify-between gap-3.5"
                    >
                      <div className="flex items-start gap-3.5 min-w-0">
                        {hit.iconUrl ? (
                          <img
                            src={hit.iconUrl}
                            alt={hit.title}
                            className="h-12 w-12 rounded-xl object-cover bg-zinc-900 border border-white/12 shrink-0"
                          />
                        ) : (
                          <div className="h-12 w-12 rounded-xl bg-zinc-900 border border-white/10 flex items-center justify-center shrink-0">
                            <Package size={22} className="text-zinc-500" />
                          </div>
                        )}
                        <div className="min-w-0 flex-1">
                          <div className="flex items-baseline justify-between gap-2">
                            <h3 className="text-[14px] font-bold text-white truncate">
                              {hit.title}
                            </h3>
                            <span className="inline-flex items-center gap-1 text-[11px] font-mono text-zinc-400 shrink-0 tabular-nums">
                              <ArrowDown size={11} className="text-emerald-400" />
                              {formatDownloads(hit.downloads)}
                            </span>
                          </div>
                          <p className="text-[11px] text-zinc-500 mt-0.5">by {hit.author}</p>
                          <p className="text-xs text-zinc-400 line-clamp-2 mt-1.5 leading-relaxed">
                            {hit.description}
                          </p>
                        </div>
                      </div>

                      <div className="flex items-center justify-between gap-3 pt-2.5 border-t border-white/[0.06]">
                        <div className="flex flex-wrap items-center gap-1.5 min-w-0">
                          {hit.categories.slice(0, 3).map((cat) => (
                            <span
                              key={cat}
                              className="rounded-md bg-white/[0.04] border border-white/[0.07] px-2 py-0.5 text-[10px] font-mono text-zinc-400 truncate max-w-[110px]"
                            >
                              {cat}
                            </span>
                          ))}
                        </div>

                        <button
                          type="button"
                          disabled={isBusy}
                          onClick={() => handleInstall(hit)}
                          className={`shrink-0 flex items-center gap-1.5 rounded-lg px-3.5 py-1.5 text-xs font-semibold transition-all active:scale-[0.97] ${
                            justInstalled
                              ? "bg-emerald-500/18 border border-emerald-500/40 text-emerald-300"
                              : "bg-emerald-500 text-zinc-950 hover:bg-emerald-400"
                          } disabled:opacity-50`}
                        >
                          {isBusy ? (
                            "Загрузка..."
                          ) : justInstalled ? (
                            <>
                              <Check size={13} weight="bold" />
                              Установлено ({justInstalled.length})
                            </>
                          ) : (
                            <>
                              <DownloadSimple size={13} weight="bold" />
                              Установить
                            </>
                          )}
                        </button>
                      </div>
                    </SpotlightCard>
                  );
                })}
              </div>
            )}
          </div>
        </div>
      )}
    </div>
  );
};
