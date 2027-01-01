(() => {
  const key = "goal-tracker-post-scroll";

  try {
    const saved = sessionStorage.getItem(key);
    if (saved) {
      sessionStorage.removeItem(key);
      const position = JSON.parse(saved);
      if (position.path === window.location.pathname && Number.isFinite(position.x) && Number.isFinite(position.y)) {
        requestAnimationFrame(() => window.scrollTo(position.x, position.y));
      }
    }
  } catch {
    // Scroll restoration is an enhancement; storage may be unavailable.
  }

  document.addEventListener("submit", (event) => {
    const form = event.target;
    if (!(form instanceof HTMLFormElement) || form.method.toLowerCase() !== "post") return;
    try {
      sessionStorage.setItem(key, JSON.stringify({
        path: window.location.pathname,
        x: window.scrollX,
        y: window.scrollY,
      }));
    } catch {
      // Keep form submission working when storage is unavailable.
    }
  });
})();
