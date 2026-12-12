import { useEffect, useLayoutEffect, useState } from "react";

export type ColorScheme = "light" | "dark";
export type ThemePreference = "auto" | ColorScheme;

const themeKey = "signoff-board.theme";

function isThemePreference(value: unknown): value is ThemePreference {
  return value === "auto" || value === "light" || value === "dark";
}

function savedTheme(): ThemePreference {
  try {
    const saved = localStorage.getItem(themeKey);
    if (isThemePreference(saved)) return saved;
  } catch {
    // An embedded board can still keep the choice for the current view.
  }
  return "auto";
}

export function useTheme(previous?: ThemePreference, setWindowTheme?: (theme: ColorScheme | null) => Promise<void>) {
  const [theme, setTheme] = useState(() => previous ?? savedTheme());

  useLayoutEffect(() => {
    const root = document.documentElement;
    const system = window.matchMedia("(prefers-color-scheme: dark)");
    const apply = () => {
      const systemTheme = system.matches ? "dark" : "light";
      root.dataset.theme = theme === "auto" ? root.dataset.hostTheme ?? systemTheme : theme;
    };
    root.dataset.themePreference = theme;
    apply();
    if (theme !== "auto") return;
    const hostChanges = new MutationObserver(apply);
    hostChanges.observe(root, { attributes: true, attributeFilter: ["data-host-theme"] });
    system.addEventListener("change", apply);
    return () => {
      hostChanges.disconnect();
      system.removeEventListener("change", apply);
    };
  }, [theme]);

  useEffect(() => {
    void setWindowTheme?.(theme === "auto" ? null : theme).catch((error: unknown) => {
      console.warn("Could not update the window appearance.", error);
    });
  }, [setWindowTheme, theme]);

  function selectTheme(value: string) {
    if (!isThemePreference(value)) return;
    setTheme(value);
    try { localStorage.setItem(themeKey, value); } catch { /* The active board still remembers it. */ }
  }

  return { theme, selectTheme };
}
