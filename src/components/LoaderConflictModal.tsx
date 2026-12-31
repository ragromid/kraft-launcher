import React from "react";
import { motion } from "framer-motion";
import { WarningCircle, ArrowsLeftRight, Play, X } from "@phosphor-icons/react";
import { formatLoaderLabel } from "../lib/api";
import type { LaunchCompatibilityCheck } from "../lib/types";
import { LoaderCrest } from "./LoaderCrest";

interface LoaderConflictModalProps {
  conflict: LaunchCompatibilityCheck;
  switching: boolean;
  onSwitchAndPlay: () => void;
  onCancel: () => void;
}

export const LoaderConflictModal: React.FC<LoaderConflictModalProps> = ({
  conflict,
  switching,
  onSwitchAndPlay,
  onCancel,
}) => {
  const targetLoader = conflict.serverLoader ?? conflict.clientLoader;
  const targetVersion = conflict.serverMcVersion ?? conflict.clientMcVersion;

  return (
    <div
      className="fixed inset-0 z-50 flex items-center justify-center bg-black/75 backdrop-blur-md p-4"
      onClick={switching ? undefined : onCancel}
    >
      <motion.div
        initial={{ opacity: 0, scale: 0.95, y: 12 }}
        animate={{ opacity: 1, scale: 1, y: 0 }}
        exit={{ opacity: 0, scale: 0.95, y: 12 }}
        transition={{ type: "spring", stiffness: 260, damping: 24 }}
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-lg rounded-2xl glass-panel overflow-hidden border border-amber-500/30"
      >
        {/* Header */}
        <div className="flex items-start justify-between gap-3 px-6 py-4 border-b border-white/[0.08] bg-amber-500/[0.07]">
          <div className="flex items-center gap-3">
            <div className="h-9 w-9 rounded-xl bg-amber-500/18 border border-amber-400/40 flex items-center justify-center text-amber-300 shrink-0">
              <WarningCircle size={20} weight="duotone" />
            </div>
            <div>
              <h2 className="text-sm font-bold text-white leading-none">
                Конфликт загрузчика или версии
              </h2>
              <p className="text-[11px] text-amber-200/85 mt-1 font-mono">
                {conflict.serverAddress || "Сервер"}
              </p>
            </div>
          </div>

          <button
            type="button"
            disabled={switching}
            onClick={onCancel}
            className="p-1.5 rounded-lg text-zinc-400 hover:text-white hover:bg-white/[0.07] transition-colors disabled:opacity-40"
            aria-label="Закрыть"
          >
            <X size={17} />
          </button>
        </div>

        {/* Body */}
        <div className="p-6 space-y-5">
          <p className="text-xs text-zinc-300 leading-relaxed">
            {conflict.reason ||
              "Загрузчик или версия Minecraft в твоём профиле не совпадают с сервером. Запуск остановлен, чтобы избежать ошибки подключения."}
          </p>

          {/* Client vs Server Side-by-Side Comparison */}
          <div className="grid grid-cols-[1fr_auto_1fr] items-center gap-3">
            <div className="rounded-xl border border-red-500/25 bg-red-500/[0.07] p-3.5">
              <div className="text-[10px] uppercase tracking-wider font-semibold text-red-300/85">
                Сейчас у тебя
              </div>
              <div className="flex items-center gap-2.5 mt-2">
                <LoaderCrest loader={conflict.clientLoader} size={22} />
                <div className="min-w-0">
                  <div className="text-sm font-bold text-white truncate">
                    {formatLoaderLabel(conflict.clientLoader)}
                  </div>
                  <div className="text-[11px] font-mono text-zinc-400">
                    MC {conflict.clientMcVersion}
                  </div>
                </div>
              </div>
            </div>

            <div className="h-8 w-8 rounded-full bg-white/[0.06] border border-white/10 flex items-center justify-center text-zinc-400 shrink-0">
              <ArrowsLeftRight size={15} />
            </div>

            <div className="rounded-xl border border-emerald-500/35 bg-emerald-500/[0.1] p-3.5">
              <div className="text-[10px] uppercase tracking-wider font-semibold text-emerald-300">
                Нужно для сервера
              </div>
              <div className="flex items-center gap-2.5 mt-2">
                <LoaderCrest loader={targetLoader} size={22} />
                <div className="min-w-0">
                  <div className="text-sm font-bold text-white truncate">
                    {formatLoaderLabel(targetLoader)}
                  </div>
                  <div className="text-[11px] font-mono text-emerald-300">
                    MC {targetVersion}
                  </div>
                </div>
              </div>
            </div>
          </div>

          {conflict.matchingProfileName && (
            <p className="text-[11px] text-zinc-400">
              Найден готовый подходящий профиль:{" "}
              <span className="font-semibold text-emerald-300">
                «{conflict.matchingProfileName}»
              </span>
              . Лаунчер переключится на него автоматически.
            </p>
          )}

          {/* Actions */}
          <div className="flex items-center justify-end gap-2.5 pt-2 border-t border-white/[0.07]">
            <button
              type="button"
              disabled={switching}
              onClick={onCancel}
              className="rounded-xl border border-white/12 bg-white/[0.04] px-4 py-2.5 text-xs font-medium text-zinc-300 hover:bg-white/[0.08] disabled:opacity-40 transition-colors"
            >
              Отмена
            </button>
            <button
              type="button"
              disabled={switching}
              onClick={onSwitchAndPlay}
              className="flex items-center gap-2 rounded-xl bg-gradient-to-b from-emerald-400 via-emerald-500 to-emerald-600 px-5 py-2.5 text-xs font-bold text-zinc-950 hover:from-emerald-300 hover:to-emerald-500 disabled:opacity-50 active:scale-[0.98] transition-all shadow-[inset_0_1px_0_rgba(255,255,255,0.4),0_10px_28px_-6px_rgba(16,185,129,0.55)]"
            >
              <Play size={14} weight="fill" />
              {switching
                ? "Настройка профиля..."
                : `Поменять на ${formatLoaderLabel(targetLoader)} ${targetVersion} и играть`}
            </button>
          </div>
        </div>
      </motion.div>
    </div>
  );
};
