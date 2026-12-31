import React, { useEffect, useState } from "react";
import {
  WarningCircle,
  GlobeHemisphereWest,
  Broadcast,
  Copy,
  Check,
  HardDrives,
  ArrowsClockwise,
} from "@phosphor-icons/react";
import { api } from "../lib/api";
import type {
  AppConfig,
  Profile,
  ServerQueryResult,
  SyncHostStatus,
} from "../lib/types";
import { SpotlightCard } from "./SpotlightCard";
import { LoaderCrest } from "./LoaderCrest";

interface ServerSyncViewProps {
  activeProfile: Profile | null;
  onConfigChange: (cfg: AppConfig) => void;
}

export const ServerSyncView: React.FC<ServerSyncViewProps> = ({
  activeProfile,
  onConfigChange,
}) => {
  const [serverAddr, setServerAddr] = useState("");
  const [syncUrl, setSyncUrl] = useState("");
  const [querying, setQuerying] = useState(false);
  const [queryResult, setQueryResult] = useState<ServerQueryResult | null>(null);
  const [hostStatus, setHostStatus] = useState<SyncHostStatus | null>(null);
  const [hostBusy, setHostBusy] = useState(false);
  const [copiedUrl, setCopiedUrl] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!activeProfile) return;
    const addr = activeProfile.serverAddress ?? "";
    setServerAddr(addr);
    setSyncUrl(activeProfile.serverSyncUrl ?? "");
    setQueryResult(null);
    setError(null);

    // Auto-ping server cleanly on open (no extra button needed!)
    if (addr.trim()) {
      let active = true;
      setQuerying(true);
      api
        .queryMinecraftServer(activeProfile.id, addr)
        .then((res) => active && setQueryResult(res))
        .catch((e) => active && setError(String(e)))
        .finally(() => active && setQuerying(false));
      return () => {
        active = false;
      };
    }
  }, [activeProfile?.id]);

  useEffect(() => {
    let active = true;
    const poll = () => {
      api
        .getSyncHostStatus()
        .then((st) => active && setHostStatus(st))
        .catch(() => {});
    };
    poll();
    const timer = setInterval(poll, 4000);
    return () => {
      active = false;
      clearInterval(timer);
    };
  }, []);

  if (!activeProfile) {
    return (
      <div className="h-full flex items-center justify-center text-sm text-zinc-500">
        Сначала выберите профиль.
      </div>
    );
  }

  const isHostingThisProfile =
    Boolean(hostStatus?.running) && hostStatus?.profileId === activeProfile.id;

  const autoSave = async (nextAddr = serverAddr, nextSync = syncUrl) => {
    setError(null);
    const cleanAddr = nextAddr.trim() || null;
    const cleanSync = nextSync.trim() || null;
    try {
      const cfg = await api.updateProfile({
        ...activeProfile,
        serverAddress: cleanAddr,
        autoConnect: Boolean(cleanAddr),
        autoSyncFromServer: Boolean(cleanAddr),
        serverSyncUrl: cleanSync,
        syncRemoveExtra: true,
      });
      onConfigChange(cfg);

      if (cleanAddr) {
        setQuerying(true);
        try {
          const res = await api.queryMinecraftServer(activeProfile.id, cleanAddr);
          setQueryResult(res);
        } catch (e) {
          setError(String(e));
        } finally {
          setQuerying(false);
        }
      } else {
        setQueryResult(null);
      }
    } catch (e) {
      setError(String(e));
    }
  };

  const handleToggleHost = async () => {
    setError(null);
    setHostBusy(true);
    try {
      const st = isHostingThisProfile
        ? await api.stopSyncHost()
        : await api.startSyncHost(activeProfile.id, 25580);
      setHostStatus(st);
    } catch (e) {
      setError(String(e));
    } finally {
      setHostBusy(false);
    }
  };

  const handleCopy = async (url: string) => {
    try {
      await navigator.clipboard.writeText(url);
      setCopiedUrl(url);
      setTimeout(() => setCopiedUrl((cur) => (cur === url ? null : cur)), 1800);
    } catch {
      setError("Не удалось скопировать ссылку");
    }
  };

  return (
    <div className="h-full overflow-y-auto px-7 py-6 space-y-6 bg-[#090B0F]">
      <div className="flex items-start gap-3.5 border-b border-white/[0.08] pb-5">
        <div className="h-10 w-10 rounded-xl glass-panel flex items-center justify-center shrink-0 mt-0.5">
          <LoaderCrest loader={activeProfile.loader} size={22} />
        </div>
        <div>
          <h1 className="text-xl font-bold tracking-tight text-white">Сервер</h1>
          <p className="text-xs text-zinc-400 mt-1 max-w-2xl leading-relaxed">
            Укажи адрес сервера один раз — кнопка «Играть» на главном экране сама опросит сервер, докачает нужные моды и сразу зайдёт на него.
          </p>
        </div>
      </div>

      {error && (
        <div className="flex items-start gap-2.5 rounded-xl border border-red-500/30 bg-red-500/10 px-4 py-3 text-xs text-red-200">
          <WarningCircle size={16} className="text-red-400 shrink-0 mt-0.5" />
          <span>{error}</span>
        </div>
      )}

      {/* Server Address (auto-saves + auto-pings) */}
      <SpotlightCard className="p-5 space-y-4">
        <div className="flex items-center gap-3">
          <div className="h-8 w-8 rounded-lg bg-emerald-500/15 border border-emerald-500/30 flex items-center justify-center text-emerald-400 shrink-0">
            <GlobeHemisphereWest size={17} weight="duotone" />
          </div>
          <input
            type="text"
            value={serverAddr}
            onChange={(e) => setServerAddr(e.target.value)}
            onBlur={() => autoSave(serverAddr, syncUrl)}
            onKeyDown={(e) => {
              if (e.key === "Enter") autoSave(serverAddr, syncUrl);
            }}
            placeholder="Адрес Minecraft-сервера (например, 92.6.89.48)"
            className="flex-1 rounded-xl border border-white/[0.1] bg-[#090B0F] px-3.5 py-2.5 text-sm font-mono text-zinc-100 placeholder:text-zinc-600 focus:border-emerald-500/60 focus:outline-none"
          />
        </div>

        {querying && (
          <div className="h-14 rounded-xl bg-white/[0.04] animate-pulse" />
        )}

        {!querying && queryResult && (
          <div className="rounded-xl border border-white/[0.08] bg-[#0A0D13] overflow-hidden">
            <div className="flex flex-wrap items-center justify-between gap-4 px-4 py-3.5 border-b border-white/[0.07]">
              <div className="flex items-center gap-3 min-w-0">
                {queryResult.favicon ? (
                  <img
                    src={queryResult.favicon}
                    alt="Server icon"
                    className="h-10 w-10 rounded-lg border border-white/10 bg-zinc-900 shrink-0"
                  />
                ) : (
                  <div className="h-10 w-10 rounded-lg border border-white/10 bg-zinc-900 flex items-center justify-center shrink-0">
                    <HardDrives size={18} className="text-zinc-500" />
                  </div>
                )}
                <div className="min-w-0">
                  <div className="flex items-center gap-2">
                    <span className="text-sm font-bold text-white font-mono truncate">
                      {queryResult.address}
                    </span>
                    <span
                      className={`inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-[10px] font-mono font-semibold ${
                        queryResult.online
                          ? "bg-emerald-500/18 text-emerald-300 border border-emerald-500/35"
                          : "bg-red-500/15 text-red-300 border border-red-500/30"
                      }`}
                    >
                      <span
                        className={`h-1.5 w-1.5 rounded-full ${
                          queryResult.online ? "bg-emerald-400" : "bg-red-400"
                        }`}
                      />
                      {queryResult.online ? "ONLINE" : "OFFLINE"}
                    </span>
                  </div>
                  <p className="text-xs text-zinc-400 truncate mt-0.5">
                    {queryResult.motd || queryResult.versionName}
                  </p>
                </div>
              </div>

              <div className="flex items-center gap-4 text-xs font-mono text-zinc-400 shrink-0 tabular-nums">
                <span>
                  {queryResult.playersOnline}/{queryResult.playersMax}
                </span>
                {queryResult.latencyMs > 0 && (
                  <span className="text-emerald-400">{queryResult.latencyMs} ms</span>
                )}
                <span>Модов: {queryResult.mods.length}</span>
              </div>
            </div>

            {queryResult.note && (
              <div className="px-4 py-2.5 text-xs text-amber-200/90 bg-amber-500/[0.06]">
                {queryResult.note}
              </div>
            )}

            {queryResult.mods.length > 0 && (
              <div className="p-3.5 max-h-52 overflow-y-auto grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-2">
                {queryResult.mods.map((m) => (
                  <div
                    key={m.modId}
                    className="flex items-center justify-between gap-2 rounded-lg border border-white/[0.06] bg-[#0D1118] px-3 py-1.5 text-xs font-mono"
                  >
                    <span className="text-zinc-200 truncate">{m.modId}</span>
                    <span
                      className={`shrink-0 rounded px-1.5 py-0.5 text-[10px] font-semibold ${
                        m.installed
                          ? "bg-emerald-500/15 text-emerald-300"
                          : "bg-amber-500/15 text-amber-300"
                      }`}
                    >
                      {m.installed ? "Есть" : "Скачается"}
                    </span>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}
      </SpotlightCard>

      {/* Optional Direct P2P Host / Friend Sync Link */}
      <SpotlightCard className="p-5 space-y-4">
        <div className="flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="h-8 w-8 rounded-lg bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center text-emerald-400 shrink-0">
              <Broadcast size={17} weight="duotone" />
            </div>
            <div>
              <div className="text-sm font-semibold text-white">
                Раздавать моды и скины друзьям (Хост)
              </div>
              <div className="text-[11px] text-zinc-500 mt-0.5">
                Автосинхронизация модов и общий сервер скинов — все друзья видят скины друг друга в игре
              </div>
            </div>
          </div>

          <button
            type="button"
            disabled={hostBusy}
            onClick={handleToggleHost}
            className={`relative inline-flex h-6 w-11 shrink-0 rounded-full transition-colors ${
              isHostingThisProfile ? "bg-emerald-500" : "bg-zinc-700"
            }`}
            aria-label="Переключить раздачу модов"
          >
            <span
              className={`absolute top-0.5 left-0.5 h-5 w-5 rounded-full bg-zinc-950 transition-transform ${
                isHostingThisProfile ? "translate-x-5" : "translate-x-0"
              }`}
            />
          </button>
        </div>

        {hostStatus?.running && (
          <div className="space-y-2 pt-2 border-t border-white/[0.07]">
            {hostStatus.urls.map((url) => {
              const isCopied = copiedUrl === url;
              return (
                <div
                  key={url}
                  className="flex items-center justify-between gap-2 rounded-lg border border-emerald-500/25 bg-[#090B0F] px-3 py-2"
                >
                  <span className="text-xs font-mono text-emerald-300 truncate">{url}</span>
                  <button
                    type="button"
                    onClick={() => handleCopy(url)}
                    className="flex items-center gap-1 rounded bg-white/[0.06] hover:bg-white/[0.12] px-2.5 py-1 text-[11px] text-zinc-200 shrink-0"
                  >
                    {isCopied ? <Check size={12} className="text-emerald-400" /> : <Copy size={12} />}
                    {isCopied ? "Скопировано" : "Копировать"}
                  </button>
                </div>
              );
            })}
          </div>
        )}

        <div className="pt-3 border-t border-white/[0.07] flex items-center gap-3">
          <ArrowsClockwise size={16} className="text-zinc-500 shrink-0" />
          <input
            type="text"
            value={syncUrl}
            onChange={(e) => setSyncUrl(e.target.value)}
            onBlur={() => autoSave(serverAddr, syncUrl)}
            onKeyDown={(e) => {
              if (e.key === "Enter") autoSave(serverAddr, syncUrl);
            }}
            placeholder="Ссылка на сборку друга (опционально) — синхронизируется сама при нажатии «Играть»"
            className="flex-1 bg-transparent text-xs font-mono text-zinc-200 placeholder:text-zinc-600 focus:outline-none"
          />
        </div>
      </SpotlightCard>
    </div>
  );
};
