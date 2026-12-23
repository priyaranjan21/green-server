"use strict";
// Small drawing helpers. `html` escapes every value, so server output can never become markup.
class Markup { constructor(text) { this.text = text; } }
const plain = (value) => {
  if (value instanceof Markup) return value.text;
  if (Array.isArray(value)) return value.map(plain).join("");
  if (value === null || value === undefined || value === false) return "";
  return String(value).replace(/[&<>"']/g, (c) => `&#${c.charCodeAt(0)};`);
};
const html = (parts, ...values) => new Markup(parts.reduce((all, part, i) => all + plain(values[i - 1]) + part));

// Updates only what changed. Typed text, focus, scrolling and terminals survive a refresh.
function draw(target, markup) {
  const next = document.createElement("template");
  next.innerHTML = markup.text;
  children(target, next.content);
}
function children(old, next) {
  const wanted = [...next.childNodes];
  wanted.forEach((node, i) => {
    let current = old.childNodes[i];
    // A block that something new pushed down is moved, not drawn again, so what was typed in it stays.
    const key = node.dataset?.key;
    if (key && current && current.dataset?.key !== key) {
      const same = [...old.childNodes].slice(i + 1).find((one) => one.dataset?.key === key && one.nodeName === node.nodeName);
      if (same) { old.insertBefore(same, current); current = same; }
    }
    if (!current) old.append(node);
    else if (current.nodeName !== node.nodeName || current.id !== node.id || current.dataset?.key !== node.dataset?.key) current.replaceWith(node);
    else if (node.nodeType === Node.TEXT_NODE) { if (current.data !== node.data) current.data = node.data; }
    else if (node.nodeType === Node.ELEMENT_NODE && !("keep" in node.dataset)) {
      // A section the user opened stays open.
      for (const { name } of [...current.attributes]) if (!node.hasAttribute(name) && name !== "open") current.removeAttribute(name);
      for (const { name, value } of node.attributes) if (current.getAttribute(name) !== value) current.setAttribute(name, value);
      children(current, node);
    }
  });
  while (old.childNodes.length > wanted.length) old.lastChild.remove();
}

const size = (bytes) => {
  if (bytes === null || bytes === undefined) return "–";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  while (bytes >= 1024 && i < 4) { bytes /= 1024; i += 1; }
  return `${bytes < 10 && i ? bytes.toFixed(1) : Math.round(bytes)} ${units[i]}`;
};
const mib = (n) => (n === null || n === undefined ? "–" : size(n * 1048576));
const when = (seconds) => (seconds ? new Date(seconds * 1000).toLocaleString([], { dateStyle: "medium", timeStyle: "short" }) : "–");
const icon = (name) => new Markup(`<svg class="icon" viewBox="0 0 24 24" aria-hidden="true">${ICONS[name]}</svg>`);
