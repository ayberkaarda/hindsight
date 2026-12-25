import { AxeBuilder } from "@axe-core/playwright";
import { expect, test } from "./hindsight.ts";

test("the executable shows the empty interface", async ({ page, address }) => {
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (/Content.Security.Policy/i.test(message.text())) problems.push(message.text());
  });
  await page.goto(address);
  await expect(page.getByRole("heading", { name: "No recording is open" })).toBeVisible();
  expect(page.url()).not.toContain("token");
  await page.reload();
  await expect(page.getByRole("heading", { name: "No recording is open" })).toBeVisible();
  expect(problems).toEqual([]);
  expect((await new AxeBuilder({ page }).analyze()).violations).toEqual([]);
});

test("the language can be changed and is kept", async ({ page, address }) => {
  await page.goto(address);
  await page.getByLabel("Language").selectOption("tr");
  await expect(page.getByRole("heading", { name: "Açık bir kayıt yok" })).toBeVisible();
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("lang", "tr");
});

test("an address without the token explains what is missing", async ({ page, address }) => {
  await page.goto(new URL("/", address).href);
  await expect(page.getByText("The token is missing or wrong.")).toBeVisible();
});
