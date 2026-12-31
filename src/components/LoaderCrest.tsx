import React from "react";
import type { ModLoader } from "../lib/types";

interface LoaderCrestProps {
  loader: ModLoader;
  size?: number;
  className?: string;
}

export const LoaderCrest: React.FC<LoaderCrestProps> = ({
  loader,
  size = 18,
  className = "",
}) => {
  if (loader === "vanilla") {
    return (
      <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
        <polygon points="12,2 21,7 12,12 3,7" fill="#34D399" />
        <polygon points="3,7 12,12 12,22 3,17" fill="#10B981" />
        <polygon points="21,7 12,12 12,22 21,17" fill="#059669" />
        <polygon points="3,10 12,15 21,10 21,17 12,22 3,17" fill="#785A46" fillOpacity="0.65" />
      </svg>
    );
  }
  if (loader === "fabric") {
    return (
      <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
        <rect x="4" y="4" width="16" height="16" rx="4" fill="#D6C6A5" fillOpacity="0.18" stroke="#E5D5B5" strokeWidth="1.5" />
        <path d="M8 9H16M8 12.5H14M8 16H12" stroke="#E5D5B5" strokeWidth="1.7" strokeLinecap="round" />
        <circle cx="16.5" cy="15.5" r="2" fill="#10B981" />
      </svg>
    );
  }
  if (loader === "neoforge") {
    return (
      <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
        <path
          d="M5 6L9.5 10L12 7L14.5 10L19 6L17.5 16L12 20L6.5 16L5 6Z"
          fill="#F59E0B"
          fillOpacity="0.22"
          stroke="#FBBF24"
          strokeWidth="1.5"
          strokeLinejoin="round"
        />
        <circle cx="9.5" cy="13.5" r="1.1" fill="#FDE68A" />
        <circle cx="14.5" cy="13.5" r="1.1" fill="#FDE68A" />
      </svg>
    );
  }
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="none" className={className}>
      <path
        d="M4 8H20V11C17.5 11.5 16.5 13 16.5 15H19V18H5V15H7.5C7.5 13 6.5 11.5 4 11V8Z"
        fill="#94A3B8"
        fillOpacity="0.25"
        stroke="#CBD5E1"
        strokeWidth="1.5"
        strokeLinejoin="round"
      />
    </svg>
  );
};
