// Lists whose rows switch something on and off: press a row to flip it and drag
// over other rows to give them the same state; right-click a row to keep only that one on; drag
// with the right button to keep only the rows swept. A scope (the whole Lagen tab, say) is one
// list for dragging, though its rows sit in several groups.
//
// The rows under the pointer are found with elementFromPoint on every move, not with each row's
// own pointerenter: on a fast drag the browser skips rows between two samples.

const scopes = new WeakMap();
let drag = null;

/** Makes `el` a scope: `onSet(key, on)` for one row, `onOnly(keys)` to keep only these on. */
export function dragScope(el, { onSet, onOnly }) {
  scopes.set(el, { onSet, onOnly });
  el.dataset.dragScope = "";
}

/** A row: `label` and `extra` are nodes; `extra` (buttons) does not start a drag. */
export function dragRow({ key, on, label, extra = null, title = null }) {
  const li = document.createElement("li");
  li.className = "drag-row";
  li.dataset.dragKey = key;
  li.tabIndex = 0;
  li.setAttribute("role", "checkbox");
  if (title) li.title = title;
  const box = document.createElement("span");
  box.className = "drag-box";
  box.setAttribute("aria-hidden", "true");
  li.append(box, label);
  if (extra) {
    const x = document.createElement("span");
    x.className = "drag-extra";
    x.dataset.noDrag = "";
    x.append(...[extra].flat());
    li.append(x);
  }
  setRow(li, on);
  return li;
}

function setRow(li, on) {
  li.classList.toggle("off", !on);
  li.setAttribute("aria-checked", on ? "true" : "false");
}

/** Brings every row of a scope in line with `isOn(key)`. */
export function refreshScope(el, isOn) {
  for (const li of el.querySelectorAll("[data-drag-key]")) setRow(li, isOn(li.dataset.dragKey));
}

function rowAt(x, y, scope) {
  const li = document.elementFromPoint(x, y)?.closest("[data-drag-key]");
  return li && li.closest("[data-drag-scope]") === scope ? li : null;
}

function set(scope, li, on) {
  scopes.get(scope).onSet(li.dataset.dragKey, on);
  setRow(li, on);
}

/** The keys of a scope's rows from one to another, in the order they are shown. Rows in a folded
 *  group are not shown, and a sweep over the group's heading does not take them. */
function range(scope, a, b) {
  const keys = [...scope.querySelectorAll("[data-drag-key]")]
    .filter((li) => li.getClientRects().length)
    .map((li) => li.dataset.dragKey);
  const i = keys.indexOf(a), j = keys.indexOf(b);
  if (i < 0 || j < 0) return [a];
  return keys.slice(Math.min(i, j), Math.max(i, j) + 1);
}

document.addEventListener("pointerdown", (e) => {
  const li = e.target.closest?.("[data-drag-key]");
  if (!li || e.target.closest("[data-no-drag]")) return;
  const scope = li.closest("[data-drag-scope]");
  if (!scope || !scopes.has(scope)) return;
  if (e.button === 0) {
    e.preventDefault();
    const on = li.classList.contains("off");
    drag = { scope, button: 0, on, anchor: li.dataset.dragKey, moved: true };
    set(scope, li, on);
  } else if (e.button === 2) {
    e.preventDefault();
    drag = { scope, button: 2, anchor: li.dataset.dragKey, moved: false };
  }
});

window.addEventListener("pointermove", (e) => {
  if (!drag) return;
  const li = rowAt(e.clientX, e.clientY, drag.scope);
  if (!li) return;
  const key = li.dataset.dragKey;
  if (drag.button === 0) {
    if (li.classList.contains("off") === drag.on) set(drag.scope, li, drag.on);
    return;
  }
  if (!drag.moved && key === drag.anchor) return;
  drag.moved = true;
  // Recomputed from the anchor on every move, so dragging back shrinks the range.
  scopes.get(drag.scope).onOnly(range(drag.scope, drag.anchor, key));
});

window.addEventListener("pointerup", () => {
  if (drag?.button === 2 && !drag.moved) {
    const { onOnly } = scopes.get(drag.scope);
    onOnly([drag.anchor]);
  }
  drag = null;
});

document.addEventListener("contextmenu", (e) => {
  if (e.target.closest?.("[data-drag-scope] [data-drag-key]")) e.preventDefault();
});

// The keyboard: space or enter flips the focused row.
document.addEventListener("keydown", (e) => {
  if (e.key !== " " && e.key !== "Enter") return;
  const li = e.target.closest?.("[data-drag-key]");
  if (!li || e.target !== li) return;
  const scope = li.closest("[data-drag-scope]");
  if (!scope || !scopes.has(scope)) return;
  e.preventDefault();
  set(scope, li, li.classList.contains("off"));
});
