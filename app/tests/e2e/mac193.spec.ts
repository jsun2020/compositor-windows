import { test, expect, type Page } from "@playwright/test";
import { clickMenu, noisePngBase64 } from "./helpers";

// Mac 1.9.3: a filter panel's own undo, and Up/Down stepping in numeric fields.
async function setup(page: Page) {
  await page.goto("/");
  await expect(page.getByTestId("engine-ready")).toBeVisible();
  const b64 = await page.evaluate(noisePngBase64);
  await page.evaluate(async (data) => {
    const api = (window as any).__compositor;
    const png = Uint8Array.from(atob(data), (c: string) => c.charCodeAt(0));
    const doc = api.engine.newDocument(128, 128, false);
    api.engine.importImage(doc, png, "noise", { x: 64, y: 64 });
    api.store.getState().openDocument(doc);
    await api.setZoom(1);
  }, b64);
}
const undoDepth = (page: Page) => page.evaluate(() => { const s = (window as any).__compositor.store.getState(); return s.documents[s.activeId].undoDepth; });

test("Ctrl+Z inside a filter panel steps its own settings, not the document's history", async ({ page }) => {
  await setup(page);
  const depth = await undoDepth(page);
  await clickMenu(page, "Filter", "filter-gaussian-blur");
  const radius = page.getByLabel("Radius");
  const start = await radius.inputValue();
  await radius.fill("5"); await radius.press("Enter");
  await page.waitForTimeout(800);
  await radius.fill("9"); await radius.press("Enter");
  await expect(radius).toHaveValue("9");
  await page.keyboard.press("Control+z");
  await expect(radius).toHaveValue("5");
  await page.keyboard.press("Control+z");
  await expect(radius).toHaveValue(start);
  await page.keyboard.press("Control+Shift+z");
  await expect(radius).toHaveValue("5");
  expect(await undoDepth(page)).toBe(depth);   // the document's history is untouched
  await page.getByTestId("adjust-cancel").click();
});

test("Up and Down step a numeric field by 1, Shift by 10", async ({ page }) => {
  await setup(page);
  await clickMenu(page, "Filter", "filter-gaussian-blur");
  const radius = page.getByLabel("Radius");
  await radius.fill("5"); await radius.press("Enter");
  await radius.press("ArrowUp");
  await expect(radius).toHaveValue("6");
  await radius.press("Shift+ArrowUp");
  await expect(radius).toHaveValue("16");
  await radius.press("ArrowDown");
  await expect(radius).toHaveValue("15");
  await page.getByTestId("adjust-cancel").click();
});
