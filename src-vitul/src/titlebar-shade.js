(() => {
  if (!document.documentElement || !["https:", "http:"].includes(location.protocol) || globalThis.chatgptWindowShadeInstalled) return;
  globalThis.chatgptWindowShadeInstalled = true;

  const handler = window.webkit.messageHandlers.windowShade;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 1;
  const context = canvas.getContext("2d", { willReadFrequently: true });
  const dialogs = 'dialog[open], [role="dialog"], [role="alertdialog"]';
  if (!context) return;
  const systemDark = matchMedia("(prefers-color-scheme: dark)");
  let documentKey;
  let backgroundKey;
  let background;
  let lastAppearance;
  let scheduled = false;

  function darkOpacity(style) {
    if (style.display === "none" || style.visibility !== "visible") return 0;
    context.clearRect(0, 0, 1, 1);
    context.fillStyle = "transparent";
    context.fillStyle = style.backgroundColor;
    context.fillRect(0, 0, 1, 1);
    const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
    return Math.max(red, green, blue) <= 20 ? (alpha / 255) * Number(style.opacity) : 0;
  }

  function backdropOpacity() {
    if (location.origin !== "https://chatgpt.com" || !document.querySelector(dialogs)) return 0;

    // A native dialog's backdrop paints outside its element and is not a DOM hit-test target.
    for (const dialog of document.querySelectorAll("dialog:modal")) {
      const opacity = darkOpacity(getComputedStyle(dialog, "::backdrop"));
      if (opacity) return opacity;
    }

    // Some dialogs use a full-viewport element as the backdrop.
    for (const element of document.elementsFromPoint(innerWidth / 2, 1)) {
      const style = getComputedStyle(element);
      if (style.position !== "fixed") continue;
      const { left, top, right, bottom } = element.getBoundingClientRect();
      if (left > 1 || top > 1 || right < innerWidth - 1 || bottom < innerHeight - 1) continue;
      const opacity = darkOpacity(style);
      if (opacity) return opacity;
    }
    return 0;
  }

  function pageBackground(modalOpacity) {
    const root = document.documentElement;
    const rootStyle = getComputedStyle(root);
    const scheme = rootStyle.colorScheme.split(/\s+/);
    const darkCanvas = scheme.includes("dark") && (!scheme.includes("light") || systemDark.matches);
    const colors = [rootStyle.backgroundColor, document.body ? getComputedStyle(document.body).backgroundColor : ""];
    const nextDocumentKey = `${darkCanvas},${colors.join(",")}`;
    if (modalOpacity && background && documentKey === nextDocumentKey) {
      // A dialog obscures the underlying content in hit tests. Keep the last visible surface.
      return background;
    }
    documentKey = nextDocumentKey;
    if (!modalOpacity) {
      // Include full-height content surfaces when they paint over the document background.
      for (const element of document.elementsFromPoint(innerWidth * 0.65, 1).reverse()) {
        const bounds = element.getBoundingClientRect();
        if (element !== root && element !== document.body && bounds.height >= innerHeight * 0.8) {
          colors.push(getComputedStyle(element).backgroundColor);
        }
      }
    }

    const key = `${darkCanvas},${colors.join(",")}`;
    if (key === backgroundKey) return background;
    backgroundKey = key;
    context.fillStyle = darkCanvas ? "#000" : "#fff";
    context.fillRect(0, 0, 1, 1);
    for (const color of colors) {
      if (!color) continue;
      context.fillStyle = color;
      context.fillRect(0, 0, 1, 1);
    }
    background = Array.from(context.getImageData(0, 0, 1, 1).data.slice(0, 3));
    return background;
  }

  function update() {
    scheduled = false;
    const opacity = backdropOpacity();
    const appearance = [...pageBackground(opacity), opacity];
    const key = appearance.join(",");
    if (key === lastAppearance) return;
    lastAppearance = key;
    handler.postMessage(appearance);
  }

  function schedule() {
    if (scheduled) return;
    scheduled = true;
    requestAnimationFrame(update);
  }

  new MutationObserver(schedule).observe(document.documentElement, {
    childList: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["class", "style", "content", "data-theme", "data-color-scheme", "open", "hidden", "data-state", "aria-hidden"],
  });
  for (const event of ["animationend", "transitionend", "resize", "pageshow"]) {
    addEventListener(event, schedule, true);
  }
  systemDark.addEventListener("change", schedule);
  addEventListener("pagehide", () => {
    lastAppearance = undefined;
    if (background) handler.postMessage([...background, 0]);
  });
  schedule();
})();
