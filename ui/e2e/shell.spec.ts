import { expect, test } from "./hindsight.ts";

test("the executable shows the empty interface", async ({ page, serve }) => {
  await page.goto(await serve());
  await expect(page.getByRole("heading", { name: "No recording is open" })).toBeVisible();
  expect(page.url()).not.toContain("token");
  await page.reload();
  await expect(page.getByRole("heading", { name: "No recording is open" })).toBeVisible();
});

test("the language can be changed and is kept", async ({ page, serve }) => {
  await page.goto(await serve());
  await page.getByLabel("Language").selectOption("tr");
  await expect(page.getByRole("heading", { name: "Açık bir kayıt yok" })).toBeVisible();
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("lang", "tr");
});

test("an address without the token explains what is missing", async ({ page, serve }) => {
  const address = await serve();
  await page.goto(new URL("/", address).href);
  await expect(page.getByText("The token is missing or wrong.")).toBeVisible();

  // The complete address helps in the same tab, too, and does not stay there.
  await page.goto(address);
  await expect(page.getByRole("heading", { name: "No recording is open" })).toBeVisible();
  expect(page.url()).not.toContain("token");
});
