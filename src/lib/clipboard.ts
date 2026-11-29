// Copying something that isn't ready when the button is clicked (a command's reply, a drawn
// image). macOS's WebKit allows a clipboard write only while the click is being handled: after an
// `await` it refuses, which read as "Couldn't copy to the clipboard" (issue #6, Copy token).
// So the write starts inside the click with a ClipboardItem whose data is a promise; the
// clipboard takes the value when it resolves. WebKit and Chromium both accept that. If the write
// is refused anyway, text falls back to a plain write after the wait (Chromium allows a few
// seconds after a click).

/**
 * Writes `data` (resolved later) to the clipboard as `type`. Call it synchronously from the click
 * handler, before any `await`. Rejects with the data's own error when the data fails (so a
 * command's message can be shown), else with the clipboard's.
 */
export async function copyWhenReady(type: "text/plain" | "image/png", data: Promise<string | Blob>): Promise<void> {
  const blob = data.then((d) => (typeof d === "string" ? new Blob([d], { type }) : d));
  // Handled here; the caller hears about a failure through the result below.
  blob.catch(() => {});
  if (typeof ClipboardItem === "function" && navigator.clipboard?.write) {
    try {
      await navigator.clipboard.write([new ClipboardItem({ [type]: blob })]);
      return;
    } catch (e) {
      await blob; // the data's own error, when that is what failed
      if (type !== "text/plain") throw e;
    }
  }
  const d = await data;
  await navigator.clipboard.writeText(typeof d === "string" ? d : await d.text());
}
