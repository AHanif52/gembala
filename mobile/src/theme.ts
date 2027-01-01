// Pen 166 "Tampilan": follow the phone, or always dark or light. The pick stays on this phone only.
const KEY = "theme";
const light = matchMedia("(prefers-color-scheme: light)");
export type Theme = "" | "dark" | "light";
export const theme = (): Theme => ((v) => (v === "dark" || v === "light" ? v : ""))(localStorage.getItem(KEY));
export function setTheme(t: Theme) {
  if (t) localStorage.setItem(KEY, t);
  else localStorage.removeItem(KEY);
  document.documentElement.dataset.theme = t || (light.matches ? "light" : "dark");
}
light.addEventListener("change", () => setTheme(theme()));
setTheme(theme());
