export const IS_MAC = /Mac/.test(navigator.platform);

const MAC_SYMBOLS = [["Alt", "⌥"], ["Shift", "⇧"], ["Ctrl", "⌘"]];

export function keyLabel(label) {
  if (!IS_MAC || !label) return label;
  const parts = label.split("+");
  const key = parts.pop();
  return MAC_SYMBOLS.filter(([name]) => parts.includes(name)).map(([, symbol]) => symbol).join("") + key;
}
