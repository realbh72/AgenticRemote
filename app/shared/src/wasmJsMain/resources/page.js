// A bug in Compose for the web can break the page when text is selected and
// deleted very quickly. What you typed is saved, so loading the page again
// fixes it. At most once every 10 seconds, so it can never loop.
addEventListener("error", (e) => {
  if (!/setBaseAndExtent/.test(e.message + (e.error?.stack ?? ""))) return;
  const last = Number(sessionStorage.getItem("reloaded") ?? 0);
  if (Date.now() - last < 10_000) return;
  sessionStorage.setItem("reloaded", String(Date.now()));
  location.reload();
});
if (typeof WebAssembly !== "object") {
  document.getElementById("loading").textContent = "This browser is too old for AgenticRemote. Please update it.";
}
