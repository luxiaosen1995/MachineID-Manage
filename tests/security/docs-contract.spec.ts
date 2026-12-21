/**
 * 文档契约：人类文档里的 npm 脚本、相对链接和开发命令必须对应当前仓库。
 * 这是对已经反复出现的文档漂移的回归测试，不把旧版说明当作事实来源。
 */
import { describe, it, expect } from "vitest";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";

const projectRoot = resolve(__dirname, "../..");
const docs = [
  "README.md",
  "README.zh-CN.md",
  "CONTRIBUTING.md",
  "SECURITY.md",
  "DISCLAIMER.md",
] as const;
const scripts = Object.keys(
  JSON.parse(readFileSync(join(projectRoot, "package.json"), "utf8")).scripts ??
    {},
);

describe("人类文档与可执行仓库保持一致", () => {
  it("提到的每个 npm run 脚本都存在于 package.json", () => {
    const missing: string[] = [];
    for (const doc of docs) {
      const source = readFileSync(join(projectRoot, doc), "utf8");
      for (const match of source.matchAll(/npm run ([a-zA-Z][\w:-]*)/g)) {
        if (!scripts.includes(match[1]))
          missing.push(`${doc}: npm run ${match[1]}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("本地 Markdown 链接目标都存在", () => {
    const missing: string[] = [];
    for (const doc of docs) {
      const source = readFileSync(join(projectRoot, doc), "utf8");
      for (const match of source.matchAll(/\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g)) {
        const target = match[1].replace(/^<|>$/g, "");
        if (/^(?:https?:|mailto:|#)/.test(target)) continue;
        const relative = decodeURIComponent(target.split("#")[0].split("?")[0]);
        if (!relative) continue;
        const file = target.startsWith("/")
          ? join(projectRoot, relative)
          : resolve(dirname(join(projectRoot, doc)), relative);
        if (!existsSync(file)) missing.push(`${doc}: ${target}`);
      }
    }
    expect(missing).toEqual([]);
  });

  it("不再推荐已移除的 cargo tauri 包装命令或无锁文件的 npm install", () => {
    for (const doc of docs) {
      const source = readFileSync(join(projectRoot, doc), "utf8");
      expect(source, doc).not.toMatch(/cargo tauri/);
      expect(source, doc).not.toMatch(/\bnpm install\b/);
    }
  });
});
