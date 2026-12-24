import { safeSetHTML } from "../sanitize.ts";

function escapeHtml(raw: string): string {
  return raw
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

function formatInline(raw: string): string {
  let out = escapeHtml(raw);
  out = out.replace(/`([^`]+)`/g, "<code>$1</code>");
  out = out.replace(/\*\*([^*]+)\*\*/g, "<strong>$1</strong>");
  out = out.replace(/\*([^*]+)\*/g, "<em>$1</em>");
  return out;
}

export function markdownToHtml(md: string): string {
  const lines = md.replace(/\r\n/g, "\n").split("\n");
  const out: string[] = [];
  let inCode = false;
  let inList = false;

  const closeList = () => {
    if (inList) {
      out.push("</ul>");
      inList = false;
    }
  };

  for (const line of lines) {
    if (line.trim().startsWith("```")) {
      closeList();
      if (!inCode) {
        out.push("<pre><code>");
        inCode = true;
      } else {
        out.push("</code></pre>");
        inCode = false;
      }
      continue;
    }

    if (inCode) {
      out.push(`${escapeHtml(line)}\n`);
      continue;
    }

    const trimmed = line.trim();
    if (!trimmed) {
      closeList();
      continue;
    }

    if (trimmed.startsWith("### ")) {
      closeList();
      out.push(`<h3>${formatInline(trimmed.slice(4))}</h3>`);
    } else if (trimmed.startsWith("## ")) {
      closeList();
      out.push(`<h2>${formatInline(trimmed.slice(3))}</h2>`);
    } else if (trimmed.startsWith("# ")) {
      closeList();
      out.push(`<h1>${formatInline(trimmed.slice(2))}</h1>`);
    } else if (trimmed.startsWith("- ") || trimmed.startsWith("* ")) {
      if (!inList) {
        out.push("<ul>");
        inList = true;
      }
      out.push(`<li>${formatInline(trimmed.slice(2))}</li>`);
    } else if (trimmed.startsWith("> ")) {
      closeList();
      out.push(`<blockquote>${formatInline(trimmed.slice(2))}</blockquote>`);
    } else {
      closeList();
      out.push(`<p>${formatInline(trimmed)}</p>`);
    }
  }

  closeList();
  if (inCode) {
    out.push("</code></pre>");
  }
  return out.join("\n");
}

export async function renderTextViewer(
  container: HTMLElement,
  content: string,
  isMarkdown: boolean,
): Promise<void> {
  container.replaceChildren();

  if (isMarkdown) {
    const article = document.createElement("article");
    article.className = "note-markdown";
    await safeSetHTML(article, markdownToHtml(content));
    container.appendChild(article);
    return;
  }

  const pre = document.createElement("pre");
  pre.className = "note-pre";
  pre.setAttribute("role", "region");
  pre.setAttribute("aria-label", "Agent metin çıktısı");
  pre.tabIndex = 0;
  const code = document.createElement("code");
  code.textContent = content;
  pre.appendChild(code);
  container.appendChild(pre);
}
