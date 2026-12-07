// Plume Viewer relay: how a viewer's address is counted (kept apart so it can be tested with Node alone).

// where a viewer comes from, as the PC will count it: an IPv4 address, or the first half (/64) of an IPv6 one
export function sourceOf(ip) {
  if (!ip) return "";
  if (!ip.includes(":")) return ip;
  const [head, tail = ""] = ip.split("::");
  const a = head ? head.split(":") : [];
  const b = tail ? tail.split(":") : [];
  const groups = ip.includes("::") ? [...a, ...Array(Math.max(0, 8 - a.length - b.length)).fill("0"), ...b] : a;
  return groups.slice(0, 4).map((g) => (parseInt(g, 16) || 0).toString(16)).join(":") + "::/64";
}
