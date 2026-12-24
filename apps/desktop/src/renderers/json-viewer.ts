/**
 * Semantic <details>/<summary> collapsible JSON tree renderer with live <search> filtering.
 */

function escapeText(value: unknown): string {
  if (value === null) return "null";
  if (typeof value === "string") return JSON.stringify(value);
  return String(value);
}

function summarizeValue(value: unknown): string {
  if (Array.isArray(value)) return `[${value.length} öğe]`;
  if (value !== null && typeof value === "object") {
    return `{${Object.keys(value as Record<string, unknown>).length} alan}`;
  }
  return "";
}

function buildJsonNode(keyLabel: string | null, value: unknown, depth: number): HTMLElement {
  const isContainer = value !== null && typeof value === "object";

  if (!isContainer) {
    const row = document.createElement("div");
    row.className = "json-leaf";
    if (keyLabel !== null) {
      const keyEl = document.createElement("span");
      keyEl.className = "json-key";
      keyEl.textContent = `${keyLabel}: `;
      row.appendChild(keyEl);
    }
    const valEl = document.createElement("span");
    const kind = value === null ? "null" : typeof value;
    valEl.className = `json-val json-${kind}`;
    valEl.textContent = escapeText(value);
    row.appendChild(valEl);
    row.dataset.searchText = `${keyLabel ?? ""} ${String(value ?? "null")}`.toLowerCase();
    return row;
  }

  const details = document.createElement("details");
  details.className = "json-branch";
  if (depth < 2) {
    details.open = true;
  }

  const summary = document.createElement("summary");
  summary.className = "json-summary";
  if (keyLabel !== null) {
    const keyEl = document.createElement("span");
    keyEl.className = "json-key";
    keyEl.textContent = `${keyLabel} `;
    summary.appendChild(keyEl);
  }
  const badge = document.createElement("span");
  badge.className = "json-count";
  badge.textContent = summarizeValue(value);
  summary.appendChild(badge);
  details.appendChild(summary);

  const childrenWrap = document.createElement("div");
  childrenWrap.className = "json-children";

  const entries = Array.isArray(value)
    ? value.map((item, idx) => [String(idx), item] as const)
    : Object.entries(value as Record<string, unknown>);

  for (const [k, v] of entries) {
    childrenWrap.appendChild(buildJsonNode(k, v, depth + 1));
  }

  details.appendChild(childrenWrap);
  return details;
}

export function applyJsonFilter(treeRoot: HTMLElement, query: string): void {
  const q = query.trim().toLowerCase();
  const leaves = treeRoot.querySelectorAll<HTMLElement>(".json-leaf");
  const branches = treeRoot.querySelectorAll<HTMLDetailsElement>(".json-branch");

  if (!q) {
    for (const leaf of leaves) {
      leaf.hidden = false;
      leaf.classList.remove("json-match");
    }
    for (const b of branches) {
      b.hidden = false;
    }
    return;
  }

  for (const leaf of leaves) {
    const hay = leaf.dataset.searchText ?? "";
    const hit = hay.includes(q);
    leaf.hidden = !hit;
    leaf.classList.toggle("json-match", hit);
  }

  // Bottom-up visibility propagation so parent branches open when children match
  const branchList = Array.from(branches).reverse();
  for (const branch of branchList) {
    const summaryText = (branch.querySelector(":scope > summary")?.textContent ?? "").toLowerCase();
    const hasVisibleLeaf = Array.from(
      branch.querySelectorAll<HTMLElement>(":scope > .json-children > .json-leaf"),
    ).some((el) => !el.hidden);
    const hasVisibleSubBranch = Array.from(
      branch.querySelectorAll<HTMLElement>(":scope > .json-children > .json-branch"),
    ).some((el) => !el.hidden);

    if (hasVisibleLeaf || hasVisibleSubBranch || summaryText.includes(q)) {
      branch.hidden = false;
      branch.open = true;
      if (summaryText.includes(q) && !hasVisibleLeaf && !hasVisibleSubBranch) {
        for (const el of branch.querySelectorAll<HTMLElement>(".json-leaf, .json-branch")) {
          el.hidden = false;
        }
      }
    } else {
      branch.hidden = true;
    }
  }
}

export function renderJsonViewer(
  container: HTMLElement,
  rawJson: string,
  onCopy: (text: string) => void,
): void {
  container.replaceChildren();

  let parsed: unknown;
  let pretty = rawJson;
  try {
    parsed = JSON.parse(rawJson);
    pretty = JSON.stringify(parsed, null, 2);
  } catch {
    const pre = document.createElement("pre");
    pre.className = "note-pre";
    pre.setAttribute("role", "region");
    pre.setAttribute("aria-label", "Ham JSON içeriği");
    pre.tabIndex = 0;
    const code = document.createElement("code");
    code.textContent = rawJson;
    pre.appendChild(code);
    container.appendChild(pre);
    return;
  }

  const toolbar = document.createElement("div");
  toolbar.className = "viewer-toolbar";

  const searchWrap = document.createElement("search");
  searchWrap.className = "viewer-search";
  const searchInput = document.createElement("input");
  searchInput.type = "search";
  searchInput.placeholder = "Anahtar veya değer ara…";
  searchInput.setAttribute("aria-label", "JSON içinde ara");
  searchWrap.appendChild(searchInput);

  const expandBtn = document.createElement("button");
  expandBtn.type = "button";
  expandBtn.className = "mini-btn";
  expandBtn.textContent = "Tümünü Aç";

  const copyBtn = document.createElement("button");
  copyBtn.type = "button";
  copyBtn.className = "mini-btn";
  copyBtn.textContent = "JSON Kopyala";

  toolbar.append(searchWrap, expandBtn, copyBtn);

  const tree = document.createElement("div");
  tree.className = "json-tree";
  tree.appendChild(buildJsonNode(null, parsed, 0));

  searchInput.addEventListener("input", () => applyJsonFilter(tree, searchInput.value));

  let allExpanded = false;
  expandBtn.addEventListener("click", () => {
    allExpanded = !allExpanded;
    for (const d of tree.querySelectorAll<HTMLDetailsElement>("details.json-branch")) {
      d.open = allExpanded;
    }
    expandBtn.textContent = allExpanded ? "Daralt" : "Tümünü Aç";
  });

  copyBtn.addEventListener("click", () => onCopy(pretty));

  container.append(toolbar, tree);
}
