(() => {
  if (location.origin !== "https://chatgpt.com" || globalThis.chatgptPageFocusInstalled) return;
  globalThis.chatgptPageFocusInstalled = true;

  const headings = 'h1, h2, h3, h4, h5, h6, [role="heading"]';
  const property = "outline-style";
  let keyboardInput = false;
  let hiddenOutline;

  function restoreOutline() {
    if (!hiddenOutline) return;
    const { style, value, priority } = hiddenOutline;
    if (style.getPropertyValue(property) === "none" && style.getPropertyPriority(property) === "important") {
      if (value) style.setProperty(property, value, priority);
      else style.removeProperty(property);
    }
    hiddenOutline = undefined;
  }

  function updateHeadingOutline() {
    restoreOutline();
    const heading = document.activeElement;
    // Keep DOM focus for assistive technology. Only suppress the automatic outline on text headings.
    if (keyboardInput || !(heading instanceof HTMLElement) || !heading.matches(headings)
      || heading.tabIndex >= 0 || heading.isContentEditable
      || heading.closest('a, button, [role="link"], [role="button"]')) return;
    const { style } = heading;
    hiddenOutline = { style, value: style.getPropertyValue(property), priority: style.getPropertyPriority(property) };
    style.setProperty(property, "none", "important");
  }

  document.addEventListener("focusin", updateHeadingOutline, true);
  document.addEventListener("focusout", restoreOutline, true);
  document.addEventListener("pointerdown", event => {
    if (!event.isTrusted || !keyboardInput) return;
    keyboardInput = false;
    updateHeadingOutline();
  }, true);
  document.addEventListener("keydown", event => {
    if (!event.isTrusted || ["Shift", "Control", "Alt", "Meta"].includes(event.key)) return;
    keyboardInput = true;
    restoreOutline();
  }, true);
  updateHeadingOutline();
})();
