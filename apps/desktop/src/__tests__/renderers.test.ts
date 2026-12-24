import { describe, expect, it } from "vitest";
import { applyJsonFilter, renderJsonViewer } from "../renderers/json-viewer.ts";
import { markdownToHtml } from "../renderers/text-viewer.ts";
import { safeSetHTML } from "../sanitize.ts";
import { normalizeTheme } from "../types.ts";

describe("AgentSticky desktop renderers & security", () => {
  it("normalizes known themes and falls back to yellow", () => {
    expect(normalizeTheme("MINT")).toBe("mint");
    expect(normalizeTheme("slate")).toBe("slate");
    expect(normalizeTheme("unknown-color")).toBe("yellow");
  });

  it("renders collapsible <details>/<summary> JSON tree and filters matches", () => {
    const host = document.createElement("div");
    let copied = "";
    renderJsonViewer(
      host,
      JSON.stringify({ agent: "scraper", stats: { ok: true, items: 42 }, alert: "drop" }),
      (txt) => {
        copied = txt;
      },
    );

    const branches = host.querySelectorAll("details.json-branch");
    expect(branches.length).toBeGreaterThanOrEqual(2);
    expect(host.querySelectorAll("summary.json-summary").length).toBeGreaterThanOrEqual(2);

    const tree = host.querySelector<HTMLElement>(".json-tree")!;
    applyJsonFilter(tree, "drop");
    const visibleLeaves = Array.from(tree.querySelectorAll<HTMLElement>(".json-leaf")).filter(
      (el) => !el.hidden,
    );
    expect(visibleLeaves.length).toBe(1);
    expect(visibleLeaves[0].textContent).toContain("drop");

    const copyBtn = Array.from(host.querySelectorAll("button")).find((b) =>
      b.textContent?.includes("Kopyala"),
    );
    copyBtn?.click();
    expect(copied).toContain('"items": 42');
  });

  it("sanitizes unsafe HTML payloads via safeSetHTML fallback", async () => {
    const host = document.createElement("div");
    await safeSetHTML(
      host,
      '<p>Safe <strong>text</strong></p><script>alert(1)</script><img src="x" onerror="alert(2)">',
    );
    expect(host.querySelector("script")).toBeNull();
    expect(host.querySelector("img")).toBeNull();
    expect(host.textContent).toContain("Safe text");
    expect(host.querySelector("strong")?.textContent).toBe("text");
  });

  it("escapes raw HTML inside markdown conversion", () => {
    const html = markdownToHtml("# Başlık\n\n<script>boom()</script>\n- **kalın** öğe");
    expect(html).toContain("<h1>Başlık</h1>");
    expect(html).toContain("&lt;script&gt;boom()&lt;/script&gt;");
    expect(html).toContain("<li><strong>kalın</strong> öğe</li>");
  });
});
