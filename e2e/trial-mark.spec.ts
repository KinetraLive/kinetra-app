// The trial mark (core/trial_mark.rs) on a template made with AI during the Pro trial, as it goes
// on air without Pro AI: in a real browser against the real server. The server appends the mark
// (no renderer code); it shows only while the graphic is in, at the layer's bottom right, is
// hidden as soon as the graphic goes out and leaves the page with it.
import { expect, presetTest as test } from "./fixture";
import { animationsSettled, labelFields, openScreen, root } from "./preset-helpers";

test("the trial mark shows only while the graphic is in", async ({ page, presetLive }) => {
  await presetLive.cmd("trialmark classic-bar");
  await presetLive.cmd(`fields ${JSON.stringify(labelFields("classic-bar"))}`);
  const errors = await openScreen(page, presetLive.base);
  const mark = page.locator("[data-kmark]");
  // Off air the renderer shows nothing at all.
  await expect(mark).toHaveCount(0);

  await presetLive.cmd("show");
  await expect(root(page).first()).toHaveAttribute("data-state", "in");
  await expect(mark).toBeVisible();
  await expect(mark).toHaveText("Kinetra Pro trial");
  // The test layer fills the screen: the mark sits in its bottom-right corner.
  const box = await mark.boundingBox();
  expect(box).not.toBeNull();
  expect(box!.x + box!.width).toBeGreaterThan(1920 - 40);
  expect(box!.y + box!.height).toBeGreaterThan(1080 - 40);
  await animationsSettled(page);
  await page.screenshot({ path: "review/trial-mark.png", omitBackground: true });

  // The clear hides it at once (the root turns out), then it leaves with the graphic.
  await presetLive.cmd("hide");
  await expect(mark).toBeHidden();
  await expect(root(page)).toHaveCount(0, { timeout: 4000 });
  expect(errors).toEqual([]);
});
