// Runs before first paint (a classic, blocking script on purpose): applies the
// saved theme class to <html> so the page never flashes the wrong theme.
// theme.js owns the logic afterwards; keep the key and classes in sync with it.
(function () {
  var pref = "system";
  try { pref = localStorage.getItem("xp.theme") || "system"; } catch (e) { /* ignore */ }
  var dark = pref === "dark" || (pref !== "light" && !(window.matchMedia && matchMedia("(prefers-color-scheme: light)").matches));
  document.documentElement.className = dark ? "dk" : "lt";
})();
