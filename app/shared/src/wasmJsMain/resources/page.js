// Compose for the web keeps a hidden text box in the page. Keys go into that box
// first, and Compose reads them once per frame, then writes its own text and
// selection back. This goes wrong in four ways, mostly on a busy device:
// - The write undoes letters typed since, which shuffles them. So leave the box
//   alone while it holds letters that Compose has not read yet. It writes again
//   after reading them.
// - Enter only appears in the box after that write, so letters typed straight
//   after it land on the line above. So put the new line in at once.
// - Browsers skip an empty last line, so letters typed there land one line up.
//   So put a <br> after it, which makes the line real. Compose never reads that.
// - It selects text that is no longer there, which stops the app. So never
//   select past the end.
// app/e2e/typing.cjs tests all of these. Check whether this is still needed when
// updating Compose.
{
  const box = (node) => (node?.nodeType === 1 ? node : node?.parentElement)?.closest(".compose-backing-field");
  const text = Object.getOwnPropertyDescriptor(Node.prototype, "textContent");
  const select = Selection.prototype.setBaseAndExtent;
  const watched = new WeakSet();
  let unread = false;

  const write = (field, value) => {
    text.set.call(field, value);
    if (value?.endsWith("\n")) field.append(document.createElement("br"));
  };
  // Letters before a place in the box.
  const letters = (field, node, offset) => {
    const range = document.createRange();
    range.setStart(field, 0);
    range.setEnd(node, offset);
    return range.toString().length;
  };
  const changing = (e) => {
    const field = e.currentTarget;
    const range = e.getTargetRanges()[0];
    unread = true;
    // Compose asked for its frame first, so this runs just after it has read.
    requestAnimationFrame(() => { unread = false; });
    if (!range) return;
    const startOffset = letters(field, range.startContainer, range.startOffset);
    const endOffset = letters(field, range.endContainer, range.endOffset);
    // Compose keeps the range here, and takes its offsets to be numbers of letters.
    e.firstRange = { startOffset, endOffset };
    // Compose has already stopped the browser's own new line. Its one-line boxes are spans.
    if (/^insert(Paragraph|LineBreak)$/.test(e.inputType) && e.defaultPrevented && field.tagName === "DIV") {
      const all = text.get.call(field);
      write(field, all.slice(0, startOffset) + "\n" + all.slice(endOffset));
      select.call(getSelection(), field.firstChild, startOffset + 1, field.firstChild, startOffset + 1);
    }
  };
  // Added just before the box gets its first event, so after Compose's own listener.
  addEventListener("beforeinput", (e) => {
    const field = box(e.composedPath()[0]);
    if (!field || watched.has(field)) return;
    watched.add(field);
    field.addEventListener("beforeinput", changing);
    // One piece of text, because Compose counts letters from the start of a piece.
    field.addEventListener("input", () => { field.normalize(); });
  }, true);
  Object.defineProperty(HTMLElement.prototype, "textContent", {
    configurable: true,
    get: text.get,
    set(value) {
      if (box(this) !== this) text.set.call(this, value);
      else if (!unread && text.get.call(this) !== value) write(this, value);
    },
  });
  Selection.prototype.setBaseAndExtent = function (a, from, b, to) {
    if (!box(a)) return select.call(this, a, from, b, to);
    const end = (node) => (node.nodeType === 3 ? node.length : node.childNodes.length);
    if (!unread) select.call(this, a, Math.min(from, end(a)), b, Math.min(to, end(b)));
  };
}
if (typeof WebAssembly !== "object") {
  document.getElementById("loading").textContent = "This browser is too old for AgenticRemote. Please update it.";
}
