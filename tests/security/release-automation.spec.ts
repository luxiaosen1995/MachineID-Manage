/**
 * 发布自动化契约：把“禁止手动触发、三闸门阻断发布、自动构建 Windows 资产”从说明文字变成测试。
 * 只读取仓库内工作流文本，不访问网络或 GitHub。
 */
import { describe, it, expect } from "vitest";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";

const projectRoot = resolve(__dirname, "../..");
const workflow = readFileSync(
  join(projectRoot, ".github", "workflows", "release.yml"),
  "utf8",
)
  .replace(/\r\n/g, "\n")
  .split("\n")
  .filter((line) => !line.trim().startsWith("#"))
  .join("\n");

function jobBlock(name: string): string {
  const lines = workflow.split("\n");
  const start = lines.findIndex((line) => line === `  ${name}:`);
  if (start < 0) throw new Error(`missing workflow job: ${name}`);
  const rest = lines.slice(start + 1);
  const nextJob = rest.findIndex((line) => /^ {2}[A-Za-z0-9_-]+:$/.test(line));
  return [lines[start], ...(nextJob < 0 ? rest : rest.slice(0, nextJob))].join(
    "\n",
  );
}

describe("发布工作流契约", () => {
  it("仅由推送和 PR 触发，不存在手动或定时触发", () => {
    expect(workflow).not.toMatch(/\bworkflow_dispatch\b/);
    expect(workflow).not.toMatch(/\bschedule\s*:/);
    const onBlock = workflow.slice(
      workflow.indexOf("\non:") + 1,
      workflow.indexOf("\npermissions:"),
    );
    expect(onBlock).toMatch(
      /push:\s*\n\s+branches: \[main, master\]\s*\n\s+tags:\s*\n\s+- "v\*"/,
    );
    expect(onBlock).toMatch(/pull_request:\s*\n\s+branches: \[main, master\]/);
  });

  it("令牌权限最小化：默认只读，仅 create-release 获得写权限", () => {
    expect(workflow).toMatch(/\npermissions:\s*\n  contents: read\n/);
    expect(jobBlock("quality-check")).not.toContain("contents: write");
    expect(jobBlock("security-audit")).not.toContain("contents: write");
    expect(jobBlock("test")).not.toContain("contents: write");
    expect(jobBlock("release-windows")).not.toContain("contents: write");
    expect(jobBlock("create-release")).toContain("contents: write");
  });

  it("质量、安全和测试三道门禁都执行真实检查", () => {
    const quality = jobBlock("quality-check");
    for (const command of [
      "cargo fmt --all -- --check",
      "cargo clippy --all-targets --all-features -- -D warnings",
      "npm run typecheck",
      "npm run lint",
      "npm run build",
      "node scripts/release-meta.mjs check",
    ])
      expect(quality).toContain(command);

    const security = jobBlock("security-audit");
    expect(security).toContain("cargo audit");
    expect(security).toContain("npm audit --audit-level=high");

    const tests = jobBlock("test");
    expect(tests).toContain("npm run test:coverage");
    expect(tests).toContain("npm run test:e2e");
    expect(tests).toContain("cargo test --verbose");
    expect(tests).toContain("npm run build");
    expect(workflow).not.toMatch(/continue-on-error\s*:/);
  });

  it("发布 job 必须等待全部门禁并通过，且只在 master/main 或版本标签推送时运行", () => {
    const release = jobBlock("release-windows");
    const publish = jobBlock("create-release");
    const needs = (block: string) =>
      block
        .match(/needs:\s*\[([^\]]+)\]/)?.[1]
        .split(",")
        .map((item) => item.trim()) ?? [];
    expect(needs(release).sort()).toEqual([
      "quality-check",
      "security-audit",
      "test",
    ]);
    expect(needs(publish)).toEqual(["release-windows"]);

    for (const block of [release, publish]) {
      expect(block).toMatch(
        /if: github\.event_name == 'push' && \(startsWith\(github\.ref, 'refs\/tags\/v'\) \|\| github\.ref == 'refs\/heads\/master' \|\| github\.ref == 'refs\/heads\/main'\)/,
      );
    }
  });

  it("在 Windows 构建安装版、便携版和 SHA-256 校验清单，再发布 Release", () => {
    const release = jobBlock("release-windows");
    expect(release).toContain("runs-on: windows-latest");
    expect(release).toContain("npm run tauri:build");
    expect(release).toContain("scripts/create-portable.ps1");
    expect(release).toContain("SHA256SUMS.txt");
    expect(release).toContain("actions/upload-artifact@v7");
    expect(release).toContain("if-no-files-found: error");
    const publish = jobBlock("create-release");
    expect(publish).toContain("actions/download-artifact@v8");
    expect(publish).toContain("gh release create");
    expect(publish).toContain("gh release upload");
  });
});
