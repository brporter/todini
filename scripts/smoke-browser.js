import { chromium, expect } from '@playwright/test';

const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  await page.goto(process.argv[2]);
  // A blocked image still occupies space in the header.
  const logo = page.locator('.brand img');
  await expect(logo).toBeVisible();
  await expect.poll(() => logo.evaluate(image => image.naturalWidth)).toBeGreaterThan(0);

  await page.getByLabel('Task title', { exact: true }).fill('Verify packaged app');
  await page.getByRole('button', { name: 'Add task', exact: true }).click();

  const task = page.getByText('Verify packaged app', { exact: true });
  await expect(task).toBeVisible();
  await page.reload();
  await expect(task).toBeVisible();
} finally {
  await browser.close();
}
