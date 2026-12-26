import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const view = (page: Page, name: string) =>
  page.getByRole("navigation", { name: "Views" }).getByRole("button", { name }).click();

async function openSample(page: Page) {
  await page.goto("/");
  await page.getByRole("button", { name: "Open the sample" }).click();
  await expect(page.getByRole("heading", { name: "webapp" })).toBeVisible();
}

async function open(page: Page, path: string) {
  await page.goto("/");
  await page.getByLabel("Repository").fill(path);
  await page.getByRole("button", { name: "Open", exact: true }).click();
}

async function accessible(page: Page) {
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa"]).analyze();
  expect(violations.map((v) => `${v.id}: ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

let problems: string[];
test.beforeEach(({ page }) => {
  problems = [];
  page.on("pageerror", (error) => problems.push(error.message));
  page.on("console", (message) => {
    if (message.type() === "error") problems.push(message.text());
  });
});
test.afterEach(() => expect(problems).toEqual([]));

test("explores the architecture with mouse and keyboard", async ({ page }) => {
  await openSample(page);
  await view(page, "Architecture");
  const graph = page.getByRole("region", { name: "Architecture graph" });
  const auth = graph.locator('[data-id="group:src/auth"]');
  await auth.dblclick();
  const token = graph.locator('[data-id="src/auth/token.ts"]');
  await expect(token).toBeVisible();
  await token.focus();
  await page.keyboard.press("Enter");
  await expect(page.getByRole("complementary", { name: "Inspector" }).getByRole("heading", { name: "token.ts" })).toBeVisible();
  await page.keyboard.press("Enter");
  await expect(graph.locator('[data-id="src/auth/token.ts#validateToken"]')).toBeVisible();
});

test("lines end at the nodes they connect", async ({ page }) => {
  await openSample(page);
  await view(page, "Architecture");
  await page.getByRole("button", { name: "Open directories" }).click();
  await expect(page.locator('[data-id="src/main.ts"]')).toBeVisible();
  const gaps = await page.evaluate(() =>
    [...document.querySelectorAll<SVGPathElement>(".react-flow__edge-path")].map((path) => {
      const ids = path.closest<SVGElement>(".react-flow__edge")!.dataset["id"]!.split("\n");
      const matrix = path.getScreenCTM()!;
      return [path.getPointAtLength(0), path.getPointAtLength(path.getTotalLength())].map((p, i) => {
        const { x, y } = p.matrixTransform(matrix);
        const box = document.querySelector(`.react-flow__node[data-id="${CSS.escape(ids[i]!)}"]`)!.getBoundingClientRect();
        return Math.hypot(Math.max(box.left - x, 0, x - box.right), Math.max(box.top - y, 0, y - box.bottom));
      });
    }),
  );
  expect(gaps.length).toBeGreaterThan(10);
  expect(Math.max(...gaps.flat())).toBeLessThan(2);
});

test("shows the impact of a symbol and its source", async ({ page }) => {
  await openSample(page);
  await view(page, "Impact");
  await page.getByLabel("Changed component").fill("validateToken");
  await page.getByRole("button", { name: "Analyze", exact: true }).click();
  await expect(page.getByRole("heading", { name: "3 direct dependents, 5 indirect" })).toBeVisible();
  await page.getByRole("button", { name: /^authMiddleware direct/ }).click();
  await page.getByRole("button", { name: /src\/auth\/middleware.ts:\d/ }).click();
  const source = page.getByRole("dialog", { name: "src/auth/middleware.ts" });
  await expect(source.getByRole("region", { name: "Source code" })).toContainText("authMiddleware");
  await page.keyboard.press("Escape");
  await expect(source).toBeHidden();
});

test("lists real findings", async ({ page }) => {
  await openSample(page);
  await view(page, "Diagnostics");
  await page.getByLabel("Severity").selectOption("error");
  await expect(page.getByText("src/domain/user.ts must not depend on src/infrastructure/user-store.ts")).toBeVisible();
});

test("compares revisions and follows changes on disk", async ({ page }) => {
  const root = mkdtempSync(join(tmpdir(), "codeatlas-e2e-"));
  const git = (...args: string[]) =>
    execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: root });
  try {
    writeFileSync(join(root, "a.ts"), "export function a() { return 1; }\n");
    writeFileSync(join(root, "b.ts"), "import { a } from './a';\nexport function b() { return a(); }\n");
    git("init", "-q");
    git("add", ".");
    git("commit", "-qm", "first");
    await open(page, root);
    await expect(page.getByRole("status")).toContainText("2 files2 symbols");
    writeFileSync(join(root, "a.ts"), "export function a() { return 2; }\n");
    writeFileSync(join(root, "c.ts"), "import { b } from './b';\nb();\n");
    await expect(page.getByRole("status")).toContainText("3 files", { timeout: 15_000 });
    await view(page, "Changes");
    await page.getByRole("button", { name: "Compare", exact: true }).click();
    await expect(page.getByRole("heading", { name: "2 changed files" })).toBeVisible();
    await expect(page.getByText("b calls a", { exact: true })).toBeVisible();
    await expect(page.locator('.react-flow__node[data-id="c.ts"]')).toContainText("added");
    await page.getByLabel("Before").check();
    await expect(page.locator('.react-flow__node[data-id="c.ts"]')).toHaveCount(0);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test("reports a path that does not exist", async ({ page }) => {
  await open(page, "/does/not/exist");
  await expect(page.getByRole("alert")).toContainText("cannot open repository");
});

for (const scheme of ["light", "dark"] as const) {
  test(`has no detectable accessibility problems in the ${scheme} theme`, async ({ page }) => {
    await page.emulateMedia({ colorScheme: scheme });
    await page.goto("/");
    await expect(page.getByRole("heading", { name: "CodeAtlas" })).toBeVisible();
    await accessible(page);
    await openSample(page);
    for (const name of ["Overview", "Architecture", "Diagnostics", "Settings"]) {
      await view(page, name);
      await page.waitForTimeout(300);
      await accessible(page);
    }
  });
}
